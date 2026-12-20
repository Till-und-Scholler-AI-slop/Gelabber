//! Runs the selfie segmentation network on the CPU, one thread, no
//! dependencies, so that the same code serves the native core and
//! WebAssembly. It knows the operators of that model and no others.
//!
//! Pictures are rows, columns, channels (NHWC, as TFLite keeps them). The
//! loops work on [`LANES`] numbers at a time in arrays of fixed size, which
//! the compiler turns into SIMD on every target.

use crate::tflite::{Broken, Graph, Kind, Tensor, Window};

const LANES: usize = 8;
/// Pixels one call of the convolution's inner loop computes.
const TILE: usize = 4;

type Result<T> = std::result::Result<T, Broken>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    rows: usize,
    columns: usize,
    channels: usize,
}

impl Shape {
    fn of(tensor: &Tensor) -> Result<Self> {
        match tensor.shape[..] {
            [1, rows, columns, channels] if rows * columns * channels > 0 => Ok(Self {
                rows,
                columns,
                channels,
            }),
            _ => Err(Broken("not a picture")),
        }
    }

    fn len(self) -> usize {
        self.rows * self.columns * self.channels
    }
}

/// Where a window of `kernel` pixels lies on a picture.
#[derive(Debug)]
struct Placement {
    kernel: [usize; 2],
    stride: [usize; 2],
    /// Rows above and columns left of the picture.
    pad: [usize; 2],
}

impl Placement {
    fn new(window: Window, kernel: [usize; 2], input: Shape, output: Shape) -> Result<Self> {
        let sizes = [(input.rows, output.rows), (input.columns, output.columns)];
        let mut pad = [0; 2];
        for (axis, (before, after)) in sizes.into_iter().enumerate() {
            let covered = (after - 1) * window.stride[axis] + kernel[axis];
            let missing = covered.saturating_sub(before);
            if !window.same && missing > 0 {
                return Err(Broken("a window outside the picture"));
            }
            // The odd pixel goes to the end.
            pad[axis] = missing / 2;
        }
        Ok(Self {
            kernel,
            stride: window.stride,
            pad,
        })
    }
}

/// `weights` for outputs `from..from + LANES` of every input, padded with
/// zeros: `[input][lane]`.
#[derive(Debug)]
struct Dense {
    inputs: usize,
    outputs: usize,
    weights: Vec<[f32; LANES]>,
    bias: Vec<[f32; LANES]>,
}

impl Dense {
    /// `weights` is `[output][input]`.
    fn new(weights: &[f32], bias: &[f32], outputs: usize) -> Result<Self> {
        if outputs == 0 || bias.len() != outputs || !weights.len().is_multiple_of(outputs) {
            return Err(Broken("weights of another size"));
        }
        let inputs = weights.len() / outputs;
        let blocks = outputs.div_ceil(LANES);
        let mut packed = vec![[0.0; LANES]; blocks * inputs];
        let mut packed_bias = vec![[0.0; LANES]; blocks];
        for output in 0..outputs {
            let (block, lane) = (output / LANES, output % LANES);
            packed_bias[block][lane] = bias[output];
            for input in 0..inputs {
                packed[block * inputs + input][lane] = weights[output * inputs + input];
            }
        }
        Ok(Self {
            inputs,
            outputs,
            weights: packed,
            bias: packed_bias,
        })
    }

    /// Every `inputs` numbers of `input` give `outputs` numbers.
    #[inline(always)]
    fn run(&self, input: &[f32], output: &mut [f32]) {
        let tiles = input.chunks(self.inputs * TILE);
        for (input, output) in tiles.zip(output.chunks_mut(self.outputs * TILE)) {
            if input.len() == self.inputs * TILE {
                self.tile::<TILE>(input, output);
            } else {
                let rest = input.chunks_exact(self.inputs);
                for (input, output) in rest.zip(output.chunks_exact_mut(self.outputs)) {
                    self.tile::<1>(input, output);
                }
            }
        }
    }

    #[inline(always)]
    fn tile<const N: usize>(&self, input: &[f32], output: &mut [f32]) {
        let pixels: [&[f32]; N] =
            std::array::from_fn(|pixel| &input[pixel * self.inputs..][..self.inputs]);
        let blocks = self.weights.chunks_exact(self.inputs).zip(&self.bias);
        for (block, (weights, bias)) in blocks.enumerate() {
            let sums = sums(&pixels, weights, bias);
            let from = block * LANES;
            for (sum, pixel) in sums.iter().zip(output.chunks_exact_mut(self.outputs)) {
                let pixel = &mut pixel[from..];
                if let Some(pixel) = pixel.first_chunk_mut::<LANES>() {
                    *pixel = *sum;
                } else {
                    pixel.copy_from_slice(&sum[..pixel.len()]);
                }
            }
        }
    }
}

/// The hot loop: `bias` plus every input times its weights, for `N` pixels
/// and [`LANES`] outputs. The sums are a value of their own so that they stay
/// in registers. Inlined, like its callers, for [`Network::run_avx2`].
#[inline(always)]
fn sums<const N: usize>(
    pixels: &[&[f32]; N],
    weights: &[[f32; LANES]],
    bias: &[f32; LANES],
) -> [[f32; LANES]; N] {
    let pixels = pixels.map(|pixel| &pixel[..weights.len()]);
    let mut sums = [*bias; N];
    for (index, weights) in weights.iter().enumerate() {
        for pixel in 0..N {
            let value = pixels[pixel][index];
            let sum = &mut sums[pixel];
            for lane in 0..LANES {
                sum[lane] += value * weights[lane];
            }
        }
    }
    sums
}

#[derive(Debug)]
enum Work {
    /// One pixel in, one out.
    Pointwise(Dense),
    Conv(Dense, Placement),
    /// One filter per channel: `[row][column][channel]`, and the bias.
    Depthwise(Vec<f32>, Vec<f32>, Placement),
    /// Each pixel becomes a square of `n` x `n` pixels of one channel.
    Grow(Dense, usize),
    Add,
    /// The second input is one number per channel.
    Scale,
    Relu,
    HardSwish,
    Sigmoid,
    Mean,
    Resize {
        align_corners: bool,
        half_pixel_centers: bool,
    },
}

#[derive(Debug)]
struct Step {
    work: Work,
    inputs: [usize; 2],
    output: usize,
    from: Shape,
    to: Shape,
}

#[derive(Debug)]
pub struct Network {
    steps: Vec<Step>,
    /// Pictures between the steps; one that is no longer read is reused.
    slots: Vec<Vec<f32>>,
    /// A row of a convolution's windows, one after the other.
    windows: Vec<f32>,
    input: usize,
    output: usize,
    input_shape: Shape,
    output_shape: Shape,
}

impl Network {
    pub fn new(graph: &Graph) -> Result<Self> {
        Planner::new(graph).plan()
    }

    /// Rows, columns, channels.
    pub fn input_size(&self) -> [usize; 3] {
        let Shape {
            rows,
            columns,
            channels,
        } = self.input_shape;
        [rows, columns, channels]
    }

    pub fn output_size(&self) -> [usize; 3] {
        let Shape {
            rows,
            columns,
            channels,
        } = self.output_shape;
        [rows, columns, channels]
    }

    /// The picture to fill before [`Self::run`]; its values are lost there.
    pub fn input(&mut self) -> &mut [f32] {
        &mut self.slots[self.input][..self.input_shape.len()]
    }

    pub fn run(&mut self) -> &[f32] {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has AVX2.
            unsafe { self.run_avx2() };
            return &self.slots[self.output][..self.output_shape.len()];
        }
        self.run_steps();
        &self.slots[self.output][..self.output_shape.len()]
    }

    /// The same loops compiled for registers twice as wide as those every
    /// x86-64 processor has.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn run_avx2(&mut self) {
        self.run_steps();
    }

    #[inline(always)]
    fn run_steps(&mut self) {
        for step in &self.steps {
            let mut output = std::mem::take(&mut self.slots[step.output]);
            let inputs = step.inputs.map(|slot| &self.slots[slot][..]);
            step.run(inputs, &mut output[..step.to.len()], &mut self.windows);
            self.slots[step.output] = output;
        }
    }
}

impl Step {
    #[inline(always)]
    fn run(&self, inputs: [&[f32]; 2], output: &mut [f32], windows: &mut Vec<f32>) {
        let input = &inputs[0][..self.from.len()];
        let map = |output: &mut [f32], apply: fn(f32) -> f32| {
            for (to, &from) in output.iter_mut().zip(input) {
                *to = apply(from);
            }
        };
        match &self.work {
            Work::Pointwise(dense) => dense.run(input, output),
            Work::Conv(dense, placement) => {
                let row = self.to.columns * self.to.channels;
                for (index, output) in output.chunks_exact_mut(row).enumerate() {
                    gather(input, self.from, placement, index, self.to.columns, windows);
                    dense.run(windows, output);
                }
            }
            Work::Depthwise(weights, bias, placement) => {
                depthwise(input, self.from, output, self.to, weights, bias, placement);
            }
            Work::Grow(dense, side) => {
                let row = self.from.columns * self.from.channels;
                windows.resize(self.from.columns * side * side, 0.0);
                let strips = output.chunks_exact_mut(self.to.columns * side);
                for (input, strip) in input.chunks_exact(row).zip(strips) {
                    dense.run(input, windows);
                    for (column, square) in windows.chunks_exact(side * side).enumerate() {
                        for (line, values) in square.chunks_exact(*side).enumerate() {
                            let at = line * self.to.columns + column * side;
                            strip[at..at + side].copy_from_slice(values);
                        }
                    }
                }
            }
            Work::Add => {
                let sums = input.iter().zip(inputs[1]);
                for (to, (a, b)) in output.iter_mut().zip(sums) {
                    *to = a + b;
                }
            }
            Work::Scale => {
                let factors = &inputs[1][..self.to.channels];
                let pixels = input.chunks_exact(self.to.channels);
                for (to, from) in output.chunks_exact_mut(self.to.channels).zip(pixels) {
                    for (to, (a, b)) in to.iter_mut().zip(from.iter().zip(factors)) {
                        *to = a * b;
                    }
                }
            }
            Work::Relu => map(output, |x| x.max(0.0)),
            Work::HardSwish => map(output, |x| x * (x + 3.0).clamp(0.0, 6.0) / 6.0),
            Work::Sigmoid => map(output, |x| 1.0 / (1.0 + (-x).exp())),
            Work::Mean => {
                output.fill(0.0);
                for pixel in input.chunks_exact(self.from.channels) {
                    for (sum, value) in output.iter_mut().zip(pixel) {
                        *sum += value;
                    }
                }
                let pixels = (self.from.rows * self.from.columns) as f32;
                output.iter_mut().for_each(|sum| *sum /= pixels);
            }
            Work::Resize {
                align_corners,
                half_pixel_centers,
            } => {
                let positions =
                    |before, after| positions(before, after, *align_corners, *half_pixel_centers);
                let rows = positions(self.from.rows, self.to.rows);
                let columns: Vec<_> = positions(self.from.columns, self.to.columns).collect();
                let channels = self.from.channels;
                let row = self.from.columns * channels;
                let lines = output.chunks_exact_mut(self.to.columns * channels);
                for ((top, bottom, down), line) in rows.zip(lines) {
                    let (top, bottom) = (&input[top * row..][..row], &input[bottom * row..][..row]);
                    let pixels = line.chunks_exact_mut(channels);
                    for (&(left, right, across), pixel) in columns.iter().zip(pixels) {
                        let corner = |line: &'_ [f32], column: usize| column * channels..line.len();
                        let (a, b) = (&top[corner(top, left)], &top[corner(top, right)]);
                        let (c, d) = (
                            &bottom[corner(bottom, left)],
                            &bottom[corner(bottom, right)],
                        );
                        let pairs = a.iter().zip(b).zip(c.iter().zip(d));
                        for (to, ((a, b), (c, d))) in pixel.iter_mut().zip(pairs) {
                            let upper = a + (b - a) * across;
                            let lower = c + (d - c) * across;
                            *to = upper + (lower - upper) * down;
                        }
                    }
                }
            }
        }
    }
}

/// For each of `after` pixels the two of `before` it lies between, and how
/// far it is from the first.
fn positions(
    before: usize,
    after: usize,
    align_corners: bool,
    half_pixel_centers: bool,
) -> impl Iterator<Item = (usize, usize, f32)> {
    let scale = if align_corners && after > 1 {
        (before - 1) as f32 / (after - 1) as f32
    } else {
        before as f32 / after as f32
    };
    (0..after).map(move |index| {
        let at = if half_pixel_centers {
            ((index as f32 + 0.5) * scale - 0.5).max(0.0)
        } else {
            index as f32 * scale
        };
        let first = (at as usize).min(before - 1);
        (first, (first + 1).min(before - 1), at - first as f32)
    })
}

/// The windows of output row `index`, one after the other, zeros outside the
/// picture.
fn gather(
    input: &[f32],
    from: Shape,
    placement: &Placement,
    index: usize,
    columns: usize,
    windows: &mut Vec<f32>,
) {
    let [height, width] = placement.kernel;
    let line = width * from.channels;
    windows.clear();
    windows.resize(columns * height * line, 0.0);
    for (column, window) in windows.chunks_exact_mut(height * line).enumerate() {
        for (y, window) in window.chunks_exact_mut(line).enumerate() {
            let row = (index * placement.stride[0] + y).wrapping_sub(placement.pad[0]);
            if row >= from.rows {
                continue;
            }
            for (x, pixel) in window.chunks_exact_mut(from.channels).enumerate() {
                let at = (column * placement.stride[1] + x).wrapping_sub(placement.pad[1]);
                if at < from.columns {
                    let start = (row * from.columns + at) * from.channels;
                    pixel.copy_from_slice(&input[start..start + from.channels]);
                }
            }
        }
    }
}

#[inline(always)]
fn depthwise(
    input: &[f32],
    from: Shape,
    output: &mut [f32],
    to: Shape,
    weights: &[f32],
    bias: &[f32],
    placement: &Placement,
) {
    let channels = from.channels;
    let [height, width] = placement.kernel;
    // Where the window's pixels start in the picture, and their weights.
    let mut taps: Vec<(usize, usize)> = Vec::with_capacity(height * width);
    for (index, pixel) in output.chunks_exact_mut(channels).enumerate() {
        let (row, column) = (index / to.columns, index % to.columns);
        taps.clear();
        for y in 0..height {
            let line = (row * placement.stride[0] + y).wrapping_sub(placement.pad[0]);
            if line >= from.rows {
                continue;
            }
            for x in 0..width {
                let at = (column * placement.stride[1] + x).wrapping_sub(placement.pad[1]);
                if at < from.columns {
                    taps.push((
                        (line * from.columns + at) * channels,
                        (y * width + x) * channels,
                    ));
                }
            }
        }
        let (blocks, rest) = pixel.as_chunks_mut::<LANES>();
        for (block, output) in blocks.iter_mut().enumerate() {
            let lane = block * LANES;
            let part = |values: &[f32]| -> [f32; LANES] {
                *values[lane..].first_chunk().expect("a block of a pixel")
            };
            let mut sum = part(bias);
            for &(at, weight) in &taps {
                let (values, weights) = (part(&input[at..]), part(&weights[weight..]));
                for index in 0..LANES {
                    sum[index] += values[index] * weights[index];
                }
            }
            *output = sum;
        }
        let done = channels - rest.len();
        for (index, output) in rest.iter_mut().enumerate() {
            let channel = done + index;
            *output = taps.iter().fold(bias[channel], |sum, &(at, weight)| {
                sum + input[at + channel] * weights[weight + channel]
            });
        }
    }
}

/// Turns the model's graph into steps and gives every picture a slot.
struct Planner<'a> {
    graph: &'a Graph,
    /// Index of the operator that reads a tensor last.
    last_use: Vec<usize>,
    slot_of: Vec<Option<usize>>,
    sizes: Vec<usize>,
    free: Vec<usize>,
    steps: Vec<Step>,
}

impl<'a> Planner<'a> {
    fn new(graph: &'a Graph) -> Self {
        let mut last_use = vec![0; graph.tensors.len()];
        for (index, operator) in graph.operators.iter().enumerate() {
            for &input in &operator.inputs {
                if let Some(last) = last_use.get_mut(input) {
                    *last = index;
                }
            }
        }
        Self {
            graph,
            last_use,
            slot_of: vec![None; graph.tensors.len()],
            sizes: Vec::new(),
            free: Vec::new(),
            steps: Vec::new(),
        }
    }

    fn shape(&self, tensor: usize) -> Result<Shape> {
        Shape::of(
            self.graph
                .tensors
                .get(tensor)
                .ok_or(Broken("a missing tensor"))?,
        )
    }

    fn take_slot(&mut self, tensor: usize) -> Result<usize> {
        let size = self.shape(tensor)?.len();
        let slot = self.free.pop().unwrap_or_else(|| {
            self.sizes.push(0);
            self.sizes.len() - 1
        });
        self.sizes[slot] = self.sizes[slot].max(size);
        self.slot_of[tensor] = Some(slot);
        Ok(slot)
    }

    fn plan(mut self) -> Result<Network> {
        let graph = self.graph;
        // Weights are stored as 16-bit floats and unpacked by an operator.
        let mut stored: Vec<usize> = (0..graph.tensors.len()).collect();
        for operator in graph
            .operators
            .iter()
            .filter(|o| o.kind == Kind::Dequantize)
        {
            let (&[from], Some(to)) = (&operator.inputs[..], stored.get_mut(operator.output))
            else {
                return Err(Broken("a missing tensor"));
            };
            *to = from;
        }
        let weights = |tensor: usize| {
            let stored = stored
                .get(tensor)
                .and_then(|&index| graph.tensors.get(index));
            stored.ok_or(Broken("a missing tensor"))
        };

        let input = self.take_slot(graph.input)?;
        for (index, operator) in graph.operators.iter().enumerate() {
            if operator.kind == Kind::Dequantize {
                continue;
            }
            let first = *operator.inputs.first().ok_or(Broken("a missing input"))?;
            let (from, to) = (self.shape(first)?, self.shape(operator.output)?);
            let work = work(operator.kind, &operator.inputs, from, to, &weights)?;
            let second = match work {
                Work::Add | Work::Scale => {
                    let second = *operator.inputs.get(1).ok_or(Broken("a missing input"))?;
                    let shape = self.shape(second)?;
                    let wanted = if matches!(work, Work::Add) {
                        to.len()
                    } else {
                        to.channels
                    };
                    if from != to || shape.len() != wanted || shape.channels != to.channels {
                        return Err(Broken("pictures of different sizes"));
                    }
                    second
                }
                _ => first,
            };
            let slot =
                |tensor: usize| self.slot_of[tensor].ok_or(Broken("an input nothing computes"));
            let inputs = [slot(first)?, slot(second)?];
            let output = self.take_slot(operator.output)?;
            self.steps.push(Step {
                work,
                inputs,
                output,
                from,
                to,
            });
            let done = |tensor: usize| self.last_use[tensor] == index && tensor != graph.output;
            if done(first) {
                self.free.push(inputs[0]);
            }
            if second != first && done(second) {
                self.free.push(inputs[1]);
            }
        }
        let output = self.slot_of.get(graph.output).copied().flatten();
        Ok(Network {
            input,
            output: output.ok_or(Broken("an output nothing computes"))?,
            input_shape: self.shape(graph.input)?,
            output_shape: self.shape(graph.output)?,
            slots: self.sizes.iter().map(|&size| vec![0.0; size]).collect(),
            windows: Vec::new(),
            steps: self.steps,
        })
    }
}

fn work<'a>(
    kind: Kind,
    inputs: &[usize],
    from: Shape,
    to: Shape,
    weights: &impl Fn(usize) -> Result<&'a Tensor>,
) -> Result<Work> {
    let filters = || match inputs[..] {
        [_, kernel, bias] => Ok((weights(kernel)?, weights(bias)?)),
        _ => Err(Broken("a convolution without its weights")),
    };
    let same_size = |work| {
        let same = from == to;
        same.then_some(work)
            .ok_or(Broken("pictures of different sizes"))
    };
    Ok(match kind {
        Kind::Conv(window) => {
            let (kernel, bias) = filters()?;
            let &[outputs, height, width, channels] = &kernel.shape[..] else {
                return Err(Broken("weights of another size"));
            };
            let dense = Dense::new(&kernel.values, &bias.values, outputs)?;
            if outputs != to.channels
                || channels != from.channels
                || dense.inputs != height * width * channels
            {
                return Err(Broken("weights of another size"));
            }
            if [height, width] == [1, 1] && window.stride == [1, 1] {
                return same_size_but_channels(from, to).map(|()| Work::Pointwise(dense));
            }
            let placement = Placement::new(window, [height, width], from, to)?;
            Work::Conv(dense, placement)
        }
        Kind::Depthwise(window) => {
            let (kernel, bias) = filters()?;
            let &[1, height, width, channels] = &kernel.shape[..] else {
                return Err(Broken("weights of another size"));
            };
            if channels != from.channels
                || channels != to.channels
                || kernel.values.len() != height * width * channels
                || bias.values.len() != channels
            {
                return Err(Broken("weights of another size"));
            }
            let placement = Placement::new(window, [height, width], from, to)?;
            Work::Depthwise(kernel.values.clone(), bias.values.clone(), placement)
        }
        Kind::TransposedConv => {
            let (kernel, bias) = filters()?;
            let &[1, side, width, channels] = &kernel.shape[..] else {
                return Err(Broken("weights of another size"));
            };
            let grown = [from.rows * side, from.columns * side, 1];
            let &[bias] = &bias.values[..] else {
                return Err(Broken("weights of another size"));
            };
            if side != width
                || channels != from.channels
                || grown != [to.rows, to.columns, to.channels]
            {
                return Err(Broken("weights of another size"));
            }
            Work::Grow(
                Dense::new(&kernel.values, &vec![bias; side * side], side * side)?,
                side,
            )
        }
        Kind::Add => Work::Add,
        Kind::Mul => Work::Scale,
        Kind::Relu => same_size(Work::Relu)?,
        Kind::HardSwish => same_size(Work::HardSwish)?,
        Kind::Sigmoid => same_size(Work::Sigmoid)?,
        Kind::Mean if [to.rows, to.columns, to.channels] == [1, 1, from.channels] => Work::Mean,
        Kind::Mean => return Err(Broken("a mean over part of the picture")),
        Kind::Resize {
            align_corners,
            half_pixel_centers,
        } if from.channels == to.channels => Work::Resize {
            align_corners,
            half_pixel_centers,
        },
        Kind::Resize { .. } | Kind::Dequantize => {
            return Err(Broken("an operator in the wrong place"));
        }
    })
}

fn same_size_but_channels(from: Shape, to: Shape) -> Result<()> {
    if [from.rows, from.columns] == [to.rows, to.columns] {
        Ok(())
    } else {
        Err(Broken("pictures of different sizes"))
    }
}
