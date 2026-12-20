//! The built-in backgrounds: calm gradients drawn here, so there is no
//! picture whose licence matters and nothing to download.

type Colour = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Dusk,
    Sea,
    Forest,
    Sand,
}

/// A soft light on the gradient.
struct Glow {
    /// Across and down, 0 to 1.
    at: [f32; 2],
    /// Reach in picture heights.
    radius: f32,
    colour: Colour,
    strength: f32,
}

struct Scene {
    /// Top, middle, bottom.
    sky: [Colour; 3],
    glows: [Glow; 2],
}

const fn colour(rgb: u32) -> Colour {
    [
        (rgb >> 16 & 0xff) as f32,
        (rgb >> 8 & 0xff) as f32,
        (rgb & 0xff) as f32,
    ]
}

const fn glow(at: [f32; 2], radius: f32, rgb: u32, strength: f32) -> Glow {
    Glow {
        at,
        radius,
        colour: colour(rgb),
        strength,
    }
}

const fn sky(top: u32, middle: u32, bottom: u32) -> [Colour; 3] {
    [colour(top), colour(middle), colour(bottom)]
}

static DUSK: Scene = Scene {
    sky: sky(0x1d2347, 0x56437a, 0xb0708a),
    glows: [
        glow([0.22, 0.95], 0.9, 0xf0a98a, 0.55),
        glow([0.85, 0.2], 0.7, 0x3a3f7a, 0.5),
    ],
};
static SEA: Scene = Scene {
    sky: sky(0x9fcfd8, 0x4f9db0, 0x1c5670),
    glows: [
        glow([0.75, 0.05], 0.8, 0xe6f4ee, 0.6),
        glow([0.15, 0.8], 0.8, 0x2f8291, 0.5),
    ],
};
static FOREST: Scene = Scene {
    sky: sky(0x86a98a, 0x4c7a5e, 0x22463a),
    glows: [
        glow([0.3, 0.1], 0.8, 0xd5dfae, 0.5),
        glow([0.9, 0.75], 0.7, 0x2f6150, 0.5),
    ],
};
static SAND: Scene = Scene {
    sky: sky(0xefe3d0, 0xdcc5a6, 0xb5977a),
    glows: [
        glow([0.8, 0.15], 0.8, 0xfdf4e4, 0.7),
        glow([0.1, 0.9], 0.8, 0xc9a98a, 0.5),
    ],
};

impl Backdrop {
    /// In the order the settings show them.
    pub const ALL: [Self; 4] = [Self::Dusk, Self::Sea, Self::Forest, Self::Sand];

    /// As both clients store it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Dusk => "dusk",
            Self::Sea => "sea",
            Self::Forest => "forest",
            Self::Sand => "sand",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backdrop| backdrop.id() == id)
    }

    fn scene(self) -> &'static Scene {
        match self {
            Self::Dusk => &DUSK,
            Self::Sea => &SEA,
            Self::Forest => &FOREST,
            Self::Sand => &SAND,
        }
    }

    /// Red, green and blue (0 to 255) of every pixel, row by row.
    pub fn draw(self, width: usize, height: usize) -> impl Iterator<Item = [f32; 3]> {
        let scene = self.scene();
        let aspect = width as f32 / height as f32;
        (0..height * width).map(move |index| {
            let x = ((index % width) as f32 + 0.5) / width as f32;
            let y = ((index / width) as f32 + 0.5) / height as f32;
            let [top, middle, bottom] = scene.sky;
            let mut pixel = if y < 0.5 {
                mix(top, middle, smooth(y * 2.0))
            } else {
                mix(middle, bottom, smooth(y * 2.0 - 1.0))
            };
            for glow in &scene.glows {
                let (across, down) = ((x - glow.at[0]) * aspect, y - glow.at[1]);
                let distance = (across * across + down * down).sqrt() / glow.radius;
                let light = smooth((1.0 - distance).clamp(0.0, 1.0));
                pixel = mix(pixel, glow.colour, light * glow.strength);
            }
            pixel
        })
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn mix(from: Colour, to: Colour, share: f32) -> Colour {
    std::array::from_fn(|index| from[index] + (to[index] - from[index]) * share)
}
