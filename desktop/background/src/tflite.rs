//! Reads the parts of a TFLite file (a FlatBuffer) the selfie segmentation
//! model uses. Field numbers are those of TensorFlow's `schema.fbs`; every
//! read is bounds checked, so a broken file is an error and never a panic.

/// What a model file can be refused for.
#[derive(Debug, PartialEq, Eq)]
pub struct Broken(pub &'static str);

type Result<T> = std::result::Result<T, Broken>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// SAME: the output is the input divided by the stride; else VALID.
    pub same: bool,
    /// Rows, columns.
    pub stride: [usize; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dequantize,
    Conv(Window),
    Depthwise(Window),
    /// MediaPipe's `Convolution2DTransposeBias`.
    TransposedConv,
    Add,
    Mul,
    Relu,
    HardSwish,
    Sigmoid,
    /// The mean of every channel over the whole picture.
    Mean,
    Resize {
        align_corners: bool,
        half_pixel_centers: bool,
    },
}

#[derive(Debug)]
pub struct Operator {
    pub kind: Kind,
    pub inputs: Vec<usize>,
    pub output: usize,
}

#[derive(Debug)]
pub struct Tensor {
    /// Batch, rows, columns, channels for a picture.
    pub shape: Vec<usize>,
    /// Stored values; empty for what an operator computes.
    pub values: Vec<f32>,
}

#[derive(Debug)]
pub struct Graph {
    pub tensors: Vec<Tensor>,
    pub operators: Vec<Operator>,
    pub input: usize,
    pub output: usize,
}

#[derive(Clone, Copy)]
struct Table<'a> {
    file: &'a [u8],
    at: usize,
}

fn read<const N: usize>(file: &[u8], at: usize) -> Result<[u8; N]> {
    file.get(at..at.saturating_add(N))
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Broken("the file ends early"))
}

fn u32_at(file: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(read(file, at)?) as usize)
}

/// Follows the offset stored at `at`.
fn follow(file: &[u8], at: usize) -> Result<usize> {
    Ok(at.saturating_add(u32_at(file, at)?))
}

impl<'a> Table<'a> {
    /// Where field `id` is stored; `None` where the file leaves it at its
    /// default.
    fn field(self, id: usize) -> Result<Option<usize>> {
        let back = i32::from_le_bytes(read(self.file, self.at)?) as i64;
        let vtable = usize::try_from(self.at as i64 - back).map_err(|_| Broken("a bad table"))?;
        let size = u16::from_le_bytes(read(self.file, vtable)?) as usize;
        let entry = 4 + 2 * id;
        if entry + 2 > size {
            return Ok(None);
        }
        let offset = u16::from_le_bytes(read(self.file, vtable + entry)?) as usize;
        Ok((offset != 0).then(|| self.at + offset))
    }

    fn int(self, id: usize, default: i32) -> Result<i32> {
        match self.field(id)? {
            Some(at) => Ok(i32::from_le_bytes(read(self.file, at)?)),
            None => Ok(default),
        }
    }

    fn byte(self, id: usize) -> Result<u8> {
        match self.field(id)? {
            Some(at) => Ok(read::<1>(self.file, at)?[0]),
            None => Ok(0),
        }
    }

    fn table(self, id: usize) -> Result<Option<Table<'a>>> {
        let Some(at) = self.field(id)? else {
            return Ok(None);
        };
        Ok(Some(Table {
            file: self.file,
            at: follow(self.file, at)?,
        }))
    }

    /// A vector of `width` byte elements: its bytes.
    fn vector(self, id: usize, width: usize) -> Result<&'a [u8]> {
        let Some(at) = self.field(id)? else {
            return Ok(&[]);
        };
        let start = follow(self.file, at)?;
        let bytes = u32_at(self.file, start)?.saturating_mul(width);
        self.file
            .get(start + 4..(start + 4).saturating_add(bytes))
            .ok_or(Broken("a vector ends outside the file"))
    }

    fn indices(self, id: usize) -> Result<Vec<usize>> {
        self.vector(id, 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&bytes| {
                usize::try_from(i32::from_le_bytes(bytes)).map_err(|_| Broken("a missing input"))
            })
            .collect()
    }

    fn tables(self, id: usize) -> Result<Vec<Table<'a>>> {
        let bytes = self.vector(id, 4)?;
        let start = bytes.as_ptr() as usize - self.file.as_ptr() as usize;
        (0..bytes.len() / 4)
            .map(|index| {
                Ok(Table {
                    file: self.file,
                    at: follow(self.file, start + 4 * index)?,
                })
            })
            .collect()
    }
}

/// A 16-bit float, as the model stores its weights.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from(bits >> 10 & 0x1f);
    let fraction = f32::from(bits & 0x3ff) / 1024.0;
    sign * match exponent {
        0 => fraction * 2f32.powi(-14),
        31 => f32::INFINITY,
        _ => (1.0 + fraction) * 2f32.powi(exponent - 15),
    }
}

/// The converter could fold an activation into another operator; in this
/// model each one stands alone.
fn no_activation(code: u8) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Broken("an activation inside another operator"))
    }
}

fn window(options: Table, activation_field: usize) -> Result<Window> {
    let side = |id| {
        usize::try_from(options.int(id, 0)?)
            .ok()
            .filter(|&stride| stride > 0)
            .ok_or(Broken("a bad stride"))
    };
    no_activation(options.byte(activation_field)?)?;
    Ok(Window {
        same: options.byte(0)? == 0,
        stride: [side(2)?, side(1)?],
    })
}

fn kind(operator: Table, codes: &[Table]) -> Result<Kind> {
    let index = operator.int(0, 0)? as usize;
    let code = *codes.get(index).ok_or(Broken("an unknown operator code"))?;
    let number = code.int(3, 0)?.max(i32::from(code.byte(0)?));
    let options = || operator.table(4)?.ok_or(Broken("options are missing"));
    Ok(match number {
        0 => {
            no_activation(options()?.byte(0)?)?;
            Kind::Add
        }
        1 | 40 => Kind::Mean,
        3 => Kind::Conv(window(options()?, 3)?),
        4 => Kind::Depthwise(window(options()?, 4)?),
        6 => Kind::Dequantize,
        14 => Kind::Sigmoid,
        18 => {
            no_activation(options()?.byte(0)?)?;
            Kind::Mul
        }
        19 => Kind::Relu,
        23 => {
            let options = options()?;
            Kind::Resize {
                align_corners: options.byte(2)? != 0,
                half_pixel_centers: options.byte(3)? != 0,
            }
        }
        32 if code.vector(1, 1)? == b"Convolution2DTransposeBias" => Kind::TransposedConv,
        117 => Kind::HardSwish,
        _ => return Err(Broken("an operator the runtime does not know")),
    })
}

fn tensor(table: Table, buffers: &[Table]) -> Result<Tensor> {
    let buffer = buffers
        .get(table.int(2, 0)? as usize)
        .ok_or(Broken("a missing buffer"))?
        .vector(0, 1)?;
    let values = match table.byte(1)? {
        0 => buffer
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect(),
        1 => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| half(u16::from_le_bytes(b)))
            .collect(),
        // The axes of a mean and the size of a resize: shapes say the same.
        2 => Vec::new(),
        _ => return Err(Broken("an unknown number format")),
    };
    Ok(Tensor {
        shape: table.indices(0)?,
        values,
    })
}

pub fn parse(file: &[u8]) -> Result<Graph> {
    if read(file, 4)? != *b"TFL3" {
        return Err(Broken("not a TFLite model"));
    }
    let model = Table {
        file,
        at: follow(file, 0)?,
    };
    let codes = model.tables(1)?;
    let buffers = model.tables(4)?;
    let subgraphs = model.tables(2)?;
    let graph = *subgraphs.first().ok_or(Broken("no graph"))?;
    let only = |indices: Vec<usize>| match indices[..] {
        [index] => Ok(index),
        _ => Err(Broken("more than one input or output")),
    };
    Ok(Graph {
        tensors: graph
            .tables(0)?
            .into_iter()
            .map(|table| tensor(table, &buffers))
            .collect::<Result<_>>()?,
        operators: graph
            .tables(3)?
            .into_iter()
            .map(|operator| {
                Ok(Operator {
                    kind: kind(operator, &codes)?,
                    inputs: operator.indices(1)?,
                    output: only(operator.indices(2)?)?,
                })
            })
            .collect::<Result<_>>()?,
        input: only(graph.indices(1)?)?,
        output: only(graph.indices(2)?)?,
    })
}
