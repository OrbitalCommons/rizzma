//! Colormaps: mapping a normalized value in `[0, 1]` to an [`Rgba`].
//!
//! Mirrors the colormap family from `matplotlib.colors`. [`ListedColormap`]
//! holds an explicit list of colors and samples them by nearest slot.
//! [`LinearSegmentedColormap`] builds a 256-entry lookup table from per-channel
//! segment data using the same algorithm as matplotlib's `_create_lookup_table`.
//! A registry ([`colormap`]) exposes the builtin maps (and their reversed
//! variants).
//!
//! # The default colormap and the Kovesi taxonomy
//!
//! rizzma's default colormap is [`cet_l09`] (`"bgyw"`), a perceptually uniform
//! blue-green-yellow-white map from Peter Kovesi's CET collection. The CET maps
//! are designed so the *lightness* of the colors changes at a constant rate
//! along the map — the property that determines whether features in data
//! remain visible — and they are organized into a taxonomy by the shape of
//! that lightness profile:
//!
//! - **Linear** maps ([`cet_l01`], [`cet_l03`] "fire", [`cet_l05`],
//!   [`cet_l09`], [`cet_l10`]): lightness increases at a constant rate end to
//!   end. Intended for general-purpose data display; [`cet_l10`] is a
//!   deliberately low-contrast map for draping over relief shading.
//! - **Diverging** maps ([`cet_d01`], [`cet_d04`], [`cet_d07`], [`cet_d11`]):
//!   symmetric about a neutral center, for data with a meaningful reference
//!   value (e.g. zero). The lightness reversal at the center of a classic
//!   blue-white-red map creates a small perceptual flat spot, so [`cet_d07`]
//!   (blue-grey-yellow, *linear*-diverging — no reversal) is often the better
//!   choice.
//! - **Rainbow** ([`cet_r2`]): a rainbow with the perceptual contrast
//!   equalized and cyan excluded, for when a rainbow is required; small flat
//!   spots at yellow and red remain.
//! - **Cyclic** maps ([`cet_c1`], [`cet_c2`], [`cet_c3`], [`cet_c5`]): ends
//!   match with first-order continuity, for orientation or phase data.
//! - **Isoluminant** ([`cet_i1`]): constant lightness, for coloring relief
//!   shading without disturbing the shading's own lightness cues.
//!
//! The classic vendor maps the collection replaces (`jet`, `hot`, `hsv`,
//! `rainbow`) are deliberately quarantined in the
//! [`misleading`](super::misleading) module — see its documentation for why.
//!
//! Reference: Peter Kovesi. *Good Colour Maps: How to Design Them.*
//! [arXiv:1509.03700 \[cs.GR\] 2015](https://arxiv.org/abs/1509.03700).
//! Map data from <https://colorcet.com/> (CC BY 4.0).

use super::Rgba;

/// The number of entries in a [`LinearSegmentedColormap`] lookup table.
const LUT_SIZE: usize = 256;

/// Maps a normalized value in `[0, 1]` to a color.
///
/// Implementors clamp `t` to `[0, 1]` before sampling.
pub trait Colormap {
    /// Sample the colormap at `t` (clamped to `[0, 1]`).
    fn sample(&self, t: f64) -> Rgba;
}

/// A colormap defined by an explicit, ordered list of colors.
///
/// Mirrors matplotlib's `ListedColormap`. Sampling at `t` selects the nearest
/// slot: `t` is mapped to an index in `0..colors.len()`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedColormap {
    /// The colors, in order from `t = 0` to `t = 1`.
    pub colors: Vec<Rgba>,
}

impl ListedColormap {
    /// Construct a listed colormap from an ordered list of colors.
    #[must_use]
    pub fn new(colors: Vec<Rgba>) -> Self {
        Self { colors }
    }

    /// A colormap of exactly these colors, in order from `t = 0` to `t = 1`:
    /// matplotlib's `ListedColormap(colors)`, which gives each color an equal
    /// share of the range.
    ///
    /// ```
    /// use rizzma::core::color::{Colormap, ListedColormap, Rgba};
    ///
    /// let traffic = ListedColormap::from_colors(&[Rgba::GREEN, Rgba::rgb(1.0, 0.8, 0.0), Rgba::RED]);
    /// assert_eq!(traffic.sample(0.2), Rgba::GREEN);
    /// assert_eq!(traffic.sample(0.9), Rgba::RED);
    /// ```
    #[must_use]
    pub fn from_colors(colors: &[Rgba]) -> Self {
        Self::new(colors.to_vec())
    }

    /// A 256-entry colormap whose entry `i` is `f(i / 255)`, so a hand-rolled
    /// value-to-color function ports in one line and keeps its exact colors
    /// at those 256 points (matplotlib's `LinearSegmentedColormap` resolution).
    ///
    /// ```
    /// use rizzma::core::color::{Colormap, ListedColormap, Rgba};
    ///
    /// // A ramp from black to red, defined by a function.
    /// let reds = ListedColormap::from_fn(|t| Rgba::rgb(t, 0.0, 0.0));
    /// assert_eq!(reds.colors.len(), 256);
    /// assert_eq!(reds.sample(1.0), Rgba::rgb(1.0, 0.0, 0.0));
    /// ```
    #[must_use]
    pub fn from_fn(f: impl Fn(f64) -> Rgba) -> Self {
        Self::new(
            (0..LUT_SIZE)
                .map(|i| f(i as f64 / (LUT_SIZE - 1) as f64))
                .collect(),
        )
    }

    /// Return a reversed copy of this colormap (`t` mapped to `1 - t`).
    #[must_use]
    pub fn reversed(&self) -> Self {
        Self::new(self.colors.iter().rev().copied().collect())
    }
}

impl<C: Colormap + ?Sized> Colormap for std::sync::Arc<C> {
    fn sample(&self, t: f64) -> Rgba {
        (**self).sample(t)
    }
}

impl Colormap for ListedColormap {
    fn sample(&self, t: f64) -> Rgba {
        if self.colors.is_empty() {
            return Rgba::TRANSPARENT;
        }
        let n = self.colors.len();
        let t = t.clamp(0.0, 1.0);
        // Map [0, 1] onto 0..n slots, mirroring matplotlib's index selection.
        let idx = ((t * n as f64) as usize).min(n - 1);
        self.colors[idx]
    }
}

/// A single `(x, y0, y1)` row of per-channel segment data.
///
/// `x` is the position in `[0, 1]`; `y0` is the value approached from the left
/// and `y1` the value departing to the right, allowing discontinuities.
pub type SegmentPoint = (f64, f64, f64);

/// A colormap built by linearly interpolating per-channel segment data.
///
/// Mirrors matplotlib's `LinearSegmentedColormap`. Each channel is described by
/// a list of [`SegmentPoint`]s whose `x` values start at `0`, end at `1`, and
/// increase monotonically. A 256-entry lookup table is precomputed per channel
/// using the same algorithm as matplotlib's `_create_lookup_table`.
#[derive(Debug, Clone)]
pub struct LinearSegmentedColormap {
    /// Red-channel lookup table.
    r_lut: Vec<f64>,
    /// Green-channel lookup table.
    g_lut: Vec<f64>,
    /// Blue-channel lookup table.
    b_lut: Vec<f64>,
}

impl LinearSegmentedColormap {
    /// Construct from per-channel segment data.
    ///
    /// Each of `red`, `green`, `blue` is a list of `(x, y0, y1)` rows with `x`
    /// starting at `0`, ending at `1`, and monotonically increasing.
    #[must_use]
    pub fn new(red: &[SegmentPoint], green: &[SegmentPoint], blue: &[SegmentPoint]) -> Self {
        Self {
            r_lut: create_lookup_table(LUT_SIZE, red),
            g_lut: create_lookup_table(LUT_SIZE, green),
            b_lut: create_lookup_table(LUT_SIZE, blue),
        }
    }

    /// Construct from an `N x 3` table of RGB rows, evenly spaced over `[0, 1]`.
    ///
    /// This is the form used by listed data such as viridis: each row gives the
    /// `(r, g, b)` color at an evenly spaced position, and the lookup tables are
    /// resampled to `LUT_SIZE` entries.
    #[must_use]
    pub fn from_rgb_table(table: &[[f64; 3]]) -> Self {
        let n = table.len();
        let make = |channel: usize| -> Vec<SegmentPoint> {
            table
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let x = if n <= 1 {
                        0.0
                    } else {
                        i as f64 / (n - 1) as f64
                    };
                    (x, row[channel], row[channel])
                })
                .collect()
        };
        let red = make(0);
        let green = make(1);
        let blue = make(2);
        Self::new(&red, &green, &blue)
    }

    /// Construct from an `N x 3` table of 8-bit RGB rows, evenly spaced over
    /// `[0, 1]`.
    ///
    /// This is the form used by the embedded CET map data, which is stored as
    /// `u8` to keep the binary footprint small; each channel is rescaled to
    /// `0.0..=1.0`.
    #[must_use]
    pub fn from_rgb_u8_table(table: &[[u8; 3]]) -> Self {
        let rows: Vec<[f64; 3]> = table
            .iter()
            .map(|row| {
                [
                    f64::from(row[0]) / 255.0,
                    f64::from(row[1]) / 255.0,
                    f64::from(row[2]) / 255.0,
                ]
            })
            .collect();
        Self::from_rgb_table(&rows)
    }

    /// A colormap interpolating linearly between color `stops`, each a
    /// position in `[0, 1]` and the color there: matplotlib's
    /// `LinearSegmentedColormap.from_list`. The stops must start at `0`, end
    /// at `1` and increase; alpha is ignored.
    ///
    /// ```
    /// use rizzma::core::color::{Colormap, LinearSegmentedColormap, Rgba};
    ///
    /// let blue_white_red = LinearSegmentedColormap::from_list(&[
    ///     (0.0, Rgba::BLUE),
    ///     (0.5, Rgba::WHITE),
    ///     (1.0, Rgba::RED),
    /// ]);
    /// assert_eq!(blue_white_red.sample(0.0), Rgba::BLUE);
    /// ```
    #[must_use]
    pub fn from_list(stops: &[(f64, Rgba)]) -> Self {
        let channel = |pick: fn(&Rgba) -> f64| -> Vec<SegmentPoint> {
            stops.iter().map(|(x, c)| (*x, pick(c), pick(c))).collect()
        };
        Self::new(&channel(|c| c.r), &channel(|c| c.g), &channel(|c| c.b))
    }

    /// This map as its 256 lookup-table colors, which it samples exactly as
    /// a [`ListedColormap`] of them does.
    #[must_use]
    pub fn to_listed(&self) -> ListedColormap {
        ListedColormap::new(
            (0..LUT_SIZE)
                .map(|i| Rgba::rgb(self.r_lut[i], self.g_lut[i], self.b_lut[i]))
                .collect(),
        )
    }

    /// Return a reversed copy of this colormap (`t` mapped to `1 - t`).
    #[must_use]
    pub fn reversed(&self) -> Self {
        let rev = |lut: &[f64]| lut.iter().rev().copied().collect();
        Self {
            r_lut: rev(&self.r_lut),
            g_lut: rev(&self.g_lut),
            b_lut: rev(&self.b_lut),
        }
    }
}

impl Colormap for LinearSegmentedColormap {
    /// The lookup-table entry matplotlib's `Colormap.__call__` picks for `t`:
    /// `floor(t * N)`, with `t = 1` taking the last entry.
    fn sample(&self, t: f64) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let idx = ((t * LUT_SIZE as f64) as usize).min(LUT_SIZE - 1);
        Rgba::rgb(self.r_lut[idx], self.g_lut[idx], self.b_lut[idx])
    }
}

/// Build an `n`-element lookup table from `(x, y0, y1)` segment data.
///
/// Port of matplotlib's `_create_lookup_table` with `gamma == 1`. `data` must
/// start at `x = 0`, end at `x = 1`, and have monotonically increasing `x`.
fn create_lookup_table(n: usize, data: &[SegmentPoint]) -> Vec<f64> {
    assert!(n >= 1, "lookup table size must be at least 1");
    assert!(!data.is_empty(), "segment data must be non-empty");

    let xs: Vec<f64> = data.iter().map(|p| p.0).collect();
    let y0: Vec<f64> = data.iter().map(|p| p.1).collect();
    let y1: Vec<f64> = data.iter().map(|p| p.2).collect();

    if n == 1 {
        // Convention: use y0 at x == 1 for a single-element table.
        return vec![y0[y0.len() - 1].clamp(0.0, 1.0)];
    }

    // Scale segment x positions onto the index range [0, n-1].
    let scaled_x: Vec<f64> = xs.iter().map(|&x| x * (n - 1) as f64).collect();
    let mut lut = vec![0.0f64; n];
    lut[0] = y1[0];
    lut[n - 1] = y0[y0.len() - 1];

    for (i, slot) in lut.iter_mut().enumerate().take(n - 1).skip(1) {
        let xind = i as f64; // (n-1) * (i / (n-1)) with gamma == 1.
        // searchsorted(scaled_x, xind): first index where scaled_x[ind] >= xind.
        let mut ind = scaled_x.len();
        for (j, &sx) in scaled_x.iter().enumerate() {
            if sx >= xind {
                ind = j;
                break;
            }
        }
        // ind is clamped into 1..=len-1 so the interval below is valid.
        let ind = ind.clamp(1, scaled_x.len() - 1);
        let denom = scaled_x[ind] - scaled_x[ind - 1];
        let distance = if denom == 0.0 {
            0.0
        } else {
            (xind - scaled_x[ind - 1]) / denom
        };
        *slot = distance * (y0[ind] - y1[ind - 1]) + y1[ind - 1];
    }

    for v in &mut lut {
        *v = v.clamp(0.0, 1.0);
    }
    lut
}

/// The 256-entry viridis RGB data (matplotlib's `_viridis_data`).
pub const VIRIDIS_DATA: &[[f64; 3]] = &[
    [0.267004, 0.004874, 0.329415],
    [0.268510, 0.009605, 0.335427],
    [0.269944, 0.014625, 0.341379],
    [0.271305, 0.019942, 0.347269],
    [0.272594, 0.025563, 0.353093],
    [0.273809, 0.031497, 0.358853],
    [0.274952, 0.037752, 0.364543],
    [0.276022, 0.044167, 0.370164],
    [0.277018, 0.050344, 0.375715],
    [0.277941, 0.056324, 0.381191],
    [0.278791, 0.062145, 0.386592],
    [0.279566, 0.067836, 0.391917],
    [0.280267, 0.073417, 0.397163],
    [0.280894, 0.078907, 0.402329],
    [0.281446, 0.084320, 0.407414],
    [0.281924, 0.089666, 0.412415],
    [0.282327, 0.094955, 0.417331],
    [0.282656, 0.100196, 0.422160],
    [0.282910, 0.105393, 0.426902],
    [0.283091, 0.110553, 0.431554],
    [0.283197, 0.115680, 0.436115],
    [0.283229, 0.120777, 0.440584],
    [0.283187, 0.125848, 0.444960],
    [0.283072, 0.130895, 0.449241],
    [0.282884, 0.135920, 0.453427],
    [0.282623, 0.140926, 0.457517],
    [0.282290, 0.145912, 0.461510],
    [0.281887, 0.150881, 0.465405],
    [0.281412, 0.155834, 0.469201],
    [0.280868, 0.160771, 0.472899],
    [0.280255, 0.165693, 0.476498],
    [0.279574, 0.170599, 0.479997],
    [0.278826, 0.175490, 0.483397],
    [0.278012, 0.180367, 0.486697],
    [0.277134, 0.185228, 0.489898],
    [0.276194, 0.190074, 0.493001],
    [0.275191, 0.194905, 0.496005],
    [0.274128, 0.199721, 0.498911],
    [0.273006, 0.204520, 0.501721],
    [0.271828, 0.209303, 0.504434],
    [0.270595, 0.214069, 0.507052],
    [0.269308, 0.218818, 0.509577],
    [0.267968, 0.223549, 0.512008],
    [0.266580, 0.228262, 0.514349],
    [0.265145, 0.232956, 0.516599],
    [0.263663, 0.237631, 0.518762],
    [0.262138, 0.242286, 0.520837],
    [0.260571, 0.246922, 0.522828],
    [0.258965, 0.251537, 0.524736],
    [0.257322, 0.256130, 0.526563],
    [0.255645, 0.260703, 0.528312],
    [0.253935, 0.265254, 0.529983],
    [0.252194, 0.269783, 0.531579],
    [0.250425, 0.274290, 0.533103],
    [0.248629, 0.278775, 0.534556],
    [0.246811, 0.283237, 0.535941],
    [0.244972, 0.287675, 0.537260],
    [0.243113, 0.292092, 0.538516],
    [0.241237, 0.296485, 0.539709],
    [0.239346, 0.300855, 0.540844],
    [0.237441, 0.305202, 0.541921],
    [0.235526, 0.309527, 0.542944],
    [0.233603, 0.313828, 0.543914],
    [0.231674, 0.318106, 0.544834],
    [0.229739, 0.322361, 0.545706],
    [0.227802, 0.326594, 0.546532],
    [0.225863, 0.330805, 0.547314],
    [0.223925, 0.334994, 0.548053],
    [0.221989, 0.339161, 0.548752],
    [0.220057, 0.343307, 0.549413],
    [0.218130, 0.347432, 0.550038],
    [0.216210, 0.351535, 0.550627],
    [0.214298, 0.355619, 0.551184],
    [0.212395, 0.359683, 0.551710],
    [0.210503, 0.363727, 0.552206],
    [0.208623, 0.367752, 0.552675],
    [0.206756, 0.371758, 0.553117],
    [0.204903, 0.375746, 0.553533],
    [0.203063, 0.379716, 0.553925],
    [0.201239, 0.383670, 0.554294],
    [0.199430, 0.387607, 0.554642],
    [0.197636, 0.391528, 0.554969],
    [0.195860, 0.395433, 0.555276],
    [0.194100, 0.399323, 0.555565],
    [0.192357, 0.403199, 0.555836],
    [0.190631, 0.407061, 0.556089],
    [0.188923, 0.410910, 0.556326],
    [0.187231, 0.414746, 0.556547],
    [0.185556, 0.418570, 0.556753],
    [0.183898, 0.422383, 0.556944],
    [0.182256, 0.426184, 0.557120],
    [0.180629, 0.429975, 0.557282],
    [0.179019, 0.433756, 0.557430],
    [0.177423, 0.437527, 0.557565],
    [0.175841, 0.441290, 0.557685],
    [0.174274, 0.445044, 0.557792],
    [0.172719, 0.448791, 0.557885],
    [0.171176, 0.452530, 0.557965],
    [0.169646, 0.456262, 0.558030],
    [0.168126, 0.459988, 0.558082],
    [0.166617, 0.463708, 0.558119],
    [0.165117, 0.467423, 0.558141],
    [0.163625, 0.471133, 0.558148],
    [0.162142, 0.474838, 0.558140],
    [0.160665, 0.478540, 0.558115],
    [0.159194, 0.482237, 0.558073],
    [0.157729, 0.485932, 0.558013],
    [0.156270, 0.489624, 0.557936],
    [0.154815, 0.493313, 0.557840],
    [0.153364, 0.497000, 0.557724],
    [0.151918, 0.500685, 0.557587],
    [0.150476, 0.504369, 0.557430],
    [0.149039, 0.508051, 0.557250],
    [0.147607, 0.511733, 0.557049],
    [0.146180, 0.515413, 0.556823],
    [0.144759, 0.519093, 0.556572],
    [0.143343, 0.522773, 0.556295],
    [0.141935, 0.526453, 0.555991],
    [0.140536, 0.530132, 0.555659],
    [0.139147, 0.533812, 0.555298],
    [0.137770, 0.537492, 0.554906],
    [0.136408, 0.541173, 0.554483],
    [0.135066, 0.544853, 0.554029],
    [0.133743, 0.548535, 0.553541],
    [0.132444, 0.552216, 0.553018],
    [0.131172, 0.555899, 0.552459],
    [0.129933, 0.559582, 0.551864],
    [0.128729, 0.563265, 0.551229],
    [0.127568, 0.566949, 0.550556],
    [0.126453, 0.570633, 0.549841],
    [0.125394, 0.574318, 0.549086],
    [0.124395, 0.578002, 0.548287],
    [0.123463, 0.581687, 0.547445],
    [0.122606, 0.585371, 0.546557],
    [0.121831, 0.589055, 0.545623],
    [0.121148, 0.592739, 0.544641],
    [0.120565, 0.596422, 0.543611],
    [0.120092, 0.600104, 0.542530],
    [0.119738, 0.603785, 0.541400],
    [0.119512, 0.607464, 0.540218],
    [0.119423, 0.611141, 0.538982],
    [0.119483, 0.614817, 0.537692],
    [0.119699, 0.618490, 0.536347],
    [0.120081, 0.622161, 0.534946],
    [0.120638, 0.625828, 0.533488],
    [0.121380, 0.629492, 0.531973],
    [0.122312, 0.633153, 0.530398],
    [0.123444, 0.636809, 0.528763],
    [0.124780, 0.640461, 0.527068],
    [0.126326, 0.644107, 0.525311],
    [0.128087, 0.647749, 0.523491],
    [0.130067, 0.651384, 0.521608],
    [0.132268, 0.655014, 0.519661],
    [0.134692, 0.658636, 0.517649],
    [0.137339, 0.662252, 0.515571],
    [0.140210, 0.665859, 0.513427],
    [0.143303, 0.669459, 0.511215],
    [0.146616, 0.673050, 0.508936],
    [0.150148, 0.676631, 0.506589],
    [0.153894, 0.680203, 0.504172],
    [0.157851, 0.683765, 0.501686],
    [0.162016, 0.687316, 0.499129],
    [0.166383, 0.690856, 0.496502],
    [0.170948, 0.694384, 0.493803],
    [0.175707, 0.697900, 0.491033],
    [0.180653, 0.701402, 0.488189],
    [0.185783, 0.704891, 0.485273],
    [0.191090, 0.708366, 0.482284],
    [0.196571, 0.711827, 0.479221],
    [0.202219, 0.715272, 0.476084],
    [0.208030, 0.718701, 0.472873],
    [0.214000, 0.722114, 0.469588],
    [0.220124, 0.725509, 0.466226],
    [0.226397, 0.728888, 0.462789],
    [0.232815, 0.732247, 0.459277],
    [0.239374, 0.735588, 0.455688],
    [0.246070, 0.738910, 0.452024],
    [0.252899, 0.742211, 0.448284],
    [0.259857, 0.745492, 0.444467],
    [0.266941, 0.748751, 0.440573],
    [0.274149, 0.751988, 0.436601],
    [0.281477, 0.755203, 0.432552],
    [0.288921, 0.758394, 0.428426],
    [0.296479, 0.761561, 0.424223],
    [0.304148, 0.764704, 0.419943],
    [0.311925, 0.767822, 0.415586],
    [0.319809, 0.770914, 0.411152],
    [0.327796, 0.773980, 0.406640],
    [0.335885, 0.777018, 0.402049],
    [0.344074, 0.780029, 0.397381],
    [0.352360, 0.783011, 0.392636],
    [0.360741, 0.785964, 0.387814],
    [0.369214, 0.788888, 0.382914],
    [0.377779, 0.791781, 0.377939],
    [0.386433, 0.794644, 0.372886],
    [0.395174, 0.797475, 0.367757],
    [0.404001, 0.800275, 0.362552],
    [0.412913, 0.803041, 0.357269],
    [0.421908, 0.805774, 0.351910],
    [0.430983, 0.808473, 0.346476],
    [0.440137, 0.811138, 0.340967],
    [0.449368, 0.813768, 0.335384],
    [0.458674, 0.816363, 0.329727],
    [0.468053, 0.818921, 0.323998],
    [0.477504, 0.821444, 0.318195],
    [0.487026, 0.823929, 0.312321],
    [0.496615, 0.826376, 0.306377],
    [0.506271, 0.828786, 0.300362],
    [0.515992, 0.831158, 0.294279],
    [0.525776, 0.833491, 0.288127],
    [0.535621, 0.835785, 0.281908],
    [0.545524, 0.838039, 0.275626],
    [0.555484, 0.840254, 0.269281],
    [0.565498, 0.842430, 0.262877],
    [0.575563, 0.844566, 0.256415],
    [0.585678, 0.846661, 0.249897],
    [0.595839, 0.848717, 0.243329],
    [0.606045, 0.850733, 0.236712],
    [0.616293, 0.852709, 0.230052],
    [0.626579, 0.854645, 0.223353],
    [0.636902, 0.856542, 0.216620],
    [0.647257, 0.858400, 0.209861],
    [0.657642, 0.860219, 0.203082],
    [0.668054, 0.861999, 0.196293],
    [0.678489, 0.863742, 0.189503],
    [0.688944, 0.865448, 0.182725],
    [0.699415, 0.867117, 0.175971],
    [0.709898, 0.868751, 0.169257],
    [0.720391, 0.870350, 0.162603],
    [0.730889, 0.871916, 0.156029],
    [0.741388, 0.873449, 0.149561],
    [0.751884, 0.874951, 0.143228],
    [0.762373, 0.876424, 0.137064],
    [0.772852, 0.877868, 0.131109],
    [0.783315, 0.879285, 0.125405],
    [0.793760, 0.880678, 0.120005],
    [0.804182, 0.882046, 0.114965],
    [0.814576, 0.883393, 0.110347],
    [0.824940, 0.884720, 0.106217],
    [0.835270, 0.886029, 0.102646],
    [0.845561, 0.887322, 0.099702],
    [0.855810, 0.888601, 0.097452],
    [0.866013, 0.889868, 0.095953],
    [0.876168, 0.891125, 0.095250],
    [0.886271, 0.892374, 0.095374],
    [0.896320, 0.893616, 0.096335],
    [0.906311, 0.894855, 0.098125],
    [0.916242, 0.896091, 0.100717],
    [0.926106, 0.897330, 0.104071],
    [0.935904, 0.898570, 0.108131],
    [0.945636, 0.899815, 0.112838],
    [0.955300, 0.901065, 0.118128],
    [0.964894, 0.902323, 0.123941],
    [0.974417, 0.903590, 0.130215],
    [0.983868, 0.904867, 0.136897],
    [0.993248, 0.906157, 0.143936],
];

fn from_compact_rgb(encoded: &[u8]) -> LinearSegmentedColormap {
    let table = super::cmap_data::decode_rgb_table(encoded);
    LinearSegmentedColormap::from_rgb_table(&table)
}

fn from_compact_cet(deltas: &[u8; 768]) -> LinearSegmentedColormap {
    let table = super::cet_data::decode_u8_table(deltas);
    LinearSegmentedColormap::from_rgb_u8_table(&table)
}

/// Build the builtin viridis colormap from the embedded data.
#[must_use]
pub fn viridis() -> LinearSegmentedColormap {
    from_compact_rgb(super::cmap_data::VIRIDIS_COMPACT)
}

/// Build a simple grayscale colormap mapping `0 -> black`, `1 -> white`.
#[must_use]
pub fn gray() -> LinearSegmentedColormap {
    let ramp = [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)];
    LinearSegmentedColormap::new(&ramp, &ramp, &ramp)
}

/// Build the builtin magma colormap from the embedded data.
#[must_use]
pub fn magma() -> LinearSegmentedColormap {
    from_compact_rgb(super::cmap_data::MAGMA_COMPACT)
}

/// Build the builtin inferno colormap from the embedded data.
#[must_use]
pub fn inferno() -> LinearSegmentedColormap {
    from_compact_rgb(super::cmap_data::INFERNO_COMPACT)
}

/// Build the builtin plasma colormap from the embedded data.
#[must_use]
pub fn plasma() -> LinearSegmentedColormap {
    from_compact_rgb(super::cmap_data::PLASMA_COMPACT)
}

/// Build the builtin cividis colormap from the embedded data.
#[must_use]
pub fn cividis() -> LinearSegmentedColormap {
    from_compact_rgb(super::cmap_data::CIVIDIS_COMPACT)
}

/// Build the RdBu diverging colormap (red → near-white → blue) from its
/// ColorBrewer anchor colors.
#[must_use]
pub fn rdbu() -> LinearSegmentedColormap {
    LinearSegmentedColormap::from_rgb_table(&super::cmap_data::RDBU_DATA)
}

/// Build the coolwarm diverging colormap (cool blue → near-white → warm red;
/// Moreland's smooth diverging map) from its segment data.
#[must_use]
pub fn coolwarm() -> LinearSegmentedColormap {
    let make = |ys: &[f64; 33]| -> Vec<SegmentPoint> {
        ys.iter()
            .enumerate()
            .map(|(i, &y)| (i as f64 / 32.0, y, y))
            .collect()
    };
    let [r, g, b] = &super::cmap_data::COOLWARM_CHANNELS;
    LinearSegmentedColormap::new(&make(r), &make(g), &make(b))
}

/// The registry name of the default colormap ([`cet_l09`], alias `"bgyw"`).
///
/// Artists that colormap data without an explicit map name (imshow,
/// pcolormesh, contourf, hexbin, …) use this map.
pub const DEFAULT_COLORMAP: &str = "bgyw";

/// Build the default colormap: [`cet_l09`], Kovesi's perceptually uniform
/// linear blue-green-yellow-white map.
#[must_use]
pub fn default_colormap() -> LinearSegmentedColormap {
    cet_l09()
}

/// CET-L01: perceptually uniform linear grey (Kovesi, Fig. 7).
#[must_use]
pub fn cet_l01() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_L01)
}

/// CET-L03: linear black-red-yellow-white "fire" (Kovesi, Fig. 7).
#[must_use]
pub fn cet_l03() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_L03)
}

/// CET-L05: linear black-green-yellow (Kovesi, Fig. 7).
#[must_use]
pub fn cet_l05() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_L05)
}

/// CET-L09: linear blue-green-yellow-white (Kovesi, Fig. 7). The default map.
#[must_use]
pub fn cet_l09() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_L09)
}

/// CET-L10: low-contrast green-brown-white for draping over relief shading
/// (Kovesi, Fig. 20).
#[must_use]
pub fn cet_l10() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_L10)
}

/// CET-D01: diverging blue-white-red with the central lightness reversal
/// smoothed (Kovesi, Fig. 9).
#[must_use]
pub fn cet_d01() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_D01)
}

/// CET-D04: diverging blue-black-red (Kovesi, Fig. 8).
#[must_use]
pub fn cet_d04() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_D04)
}

/// CET-D07: linear-diverging blue-grey-yellow (Kovesi, Fig. 10). Diverging
/// with *no* lightness reversal, so it has no perceptual flat spot at the
/// reference value.
#[must_use]
pub fn cet_d07() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_D07)
}

/// CET-D11: diverging isoluminant cyan-grey-orange, for use over relief
/// shading (Kovesi, Fig. 8).
#[must_use]
pub fn cet_d11() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_D11)
}

/// CET-R2: the perceptually equalized rainbow — cyan excluded, contrast
/// equalized, lightness reversals smoothed (Kovesi, Fig. 11).
#[must_use]
pub fn cet_r2() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_R2)
}

/// CET-C1: cyclic magenta-red-yellow-blue from a zig-zag path (Kovesi,
/// Fig. 14). Four nameable regions for the compass directions.
#[must_use]
pub fn cet_c1() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_C1)
}

/// CET-C2: cyclic magenta-yellow-green-blue from a diamond path (Kovesi,
/// Figs. 14 and 16).
#[must_use]
pub fn cet_c2() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_C2)
}

/// CET-C3: cyclic white-red-white-blue (Kovesi, Fig. 15). Phase ambiguity at
/// 0 and 180 degrees in exchange for a diverging-style reference point.
#[must_use]
pub fn cet_c3() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_C3)
}

/// CET-C5: cyclic grey (Kovesi, Fig. 15).
#[must_use]
pub fn cet_c5() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_C5)
}

/// CET-I1: isoluminant cyan-green-orange at lightness 70 (Kovesi, Fig. 5).
/// Features are nearly invisible on its own — by design; use it to color
/// relief shading.
#[must_use]
pub fn cet_i1() -> LinearSegmentedColormap {
    from_compact_cet(&super::cet_data::CET_I1)
}

/// Look up a builtin colormap by name.
///
/// ![colormaps](https://raw.githubusercontent.com/OrbitalCommons/rizzma/gh-pages/gallery_colormaps.png)
///
/// Recognized names:
///
/// - the Kovesi / CET perceptually uniform maps by code (`"cet_l01"`,
///   `"cet_l03"`, `"cet_l05"`, `"cet_l09"`, `"cet_l10"`, `"cet_d01"`,
///   `"cet_d04"`, `"cet_d07"`, `"cet_d11"`, `"cet_r2"`, `"cet_c1"`,
///   `"cet_c2"`, `"cet_c3"`, `"cet_c5"`, `"cet_i1"`) plus the aliases
///   `"bgyw"` (= `cet_l09`, the default) and `"fire"` (= `cet_l03`); see the
///   [module docs](self) for the taxonomy,
/// - the perceptually-uniform sequential maps `"viridis"`, `"magma"`,
///   `"inferno"`, `"plasma"`, `"cividis"`,
/// - the diverging maps `"RdBu"` and `"coolwarm"`, and `"gray"`,
/// - every map's reversed variant via the matplotlib `_r` suffix
///   (`"magma_r"`, `"cet_d07_r"`, …),
/// - the deliberately quarantined vendor maps only under a `misleading:`
///   prefix (`"misleading:jet"`, `"misleading:hot"`, `"misleading:hsv"`,
///   `"misleading:rainbow"`) — see [`misleading`](super::misleading) for why
///   the prefix is required.
///
/// Returns [`None`] for unknown names (including the bare vendor names
/// `"jet"`, `"hot"`, `"hsv"`, and `"rainbow"`).
///
/// Names given with [`register_colormap`](super::register_colormap) resolve
/// too, after the builtins.
#[must_use]
pub fn colormap(name: &str) -> Option<Box<dyn Colormap>> {
    builtin_colormap(name).or_else(|| {
        super::cmap_spec::registered_colormap(name).map(|c| Box::new(c) as Box<dyn Colormap>)
    })
}

/// [`colormap`] among the builtin maps only.
pub(crate) fn builtin_colormap(name: &str) -> Option<Box<dyn Colormap>> {
    // The `_r` suffix reverses any known map rather than being a separate
    // registry entry per map.
    if let Some(base) = name.strip_suffix("_r") {
        return base_colormap(base).map(|m| Box::new(m.reversed()) as Box<dyn Colormap>);
    }
    base_colormap(name).map(|m| Box::new(m) as Box<dyn Colormap>)
}

/// [`colormap`], failing with the names to use instead when `name` doesn't
/// resolve — for callers who want an unknown name to be an error rather
/// than the default map the plotting methods fall back to.
///
/// ```
/// use rizzma::core::color::try_colormap;
///
/// assert!(try_colormap("misleading:jet").is_ok());
/// let err = try_colormap("jet").err().expect("jet is quarantined");
/// assert_eq!(err.suggestions(), ["misleading:jet", "cet_r2"]);
/// ```
///
/// # Errors
///
/// [`UnknownColormap`] when no builtin map has that name.
pub fn try_colormap(name: &str) -> Result<Box<dyn Colormap>, UnknownColormap> {
    colormap(name).ok_or_else(|| UnknownColormap::new(name))
}

/// The registry names [`colormap`] resolves, before any `_r` suffix or
/// `misleading:` prefix.
const NAMES: &[&str] = &[
    "viridis", "gray", "magma", "inferno", "plasma", "cividis", "RdBu", "coolwarm", "cet_l01",
    "cet_l03", "fire", "cet_l05", "cet_l09", "bgyw", "cet_l10", "cet_d01", "cet_d04", "cet_d07",
    "cet_d11", "cet_r2", "cet_c1", "cet_c2", "cet_c3", "cet_c5", "cet_i1",
];

/// The quarantined vendor maps: each one's exact rendition and its
/// perceptually uniform replacement.
const QUARANTINED: &[(&str, &str)] = &[
    ("jet", "cet_r2"),
    ("rainbow", "cet_r2"),
    ("hot", "cet_l03"),
    ("hsv", "cet_c1"),
];

/// A colormap name that doesn't resolve, with the names to use instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownColormap {
    name: String,
    suggestions: Vec<String>,
}

impl UnknownColormap {
    /// The unresolved `name` and what to use instead: for a quarantined
    /// vendor map its `misleading:` form and its honest replacement, else
    /// the registry names within two edits (case aside).
    fn new(name: &str) -> Self {
        let (base, suffix) = match name.strip_suffix("_r") {
            Some(base) => (base, "_r"),
            None => (name, ""),
        };
        let suggestions = match QUARANTINED.iter().find(|(vendor, _)| *vendor == base) {
            Some((vendor, honest)) => {
                vec![
                    format!("misleading:{vendor}{suffix}"),
                    format!("{honest}{suffix}"),
                ]
            }
            None => {
                let lower = base.to_ascii_lowercase();
                let distance = |known: &str| edit_distance(&lower, &known.to_ascii_lowercase());
                // Nearest first, in registry order within a distance (no
                // sort: it would cost the wasm bundle a sort instantiation).
                let mut near: Vec<&&str> = Vec::new();
                for d in 0..=2 {
                    near.extend(NAMES.iter().filter(|known| distance(known) == d));
                    // A name that differs only in case has one answer.
                    if d == 0 && !near.is_empty() {
                        break;
                    }
                }
                near.into_iter()
                    .take(3)
                    .map(|known| format!("{known}{suffix}"))
                    .collect()
            }
        };
        Self {
            name: name.to_owned(),
            suggestions,
        }
    }

    /// The name that didn't resolve.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Valid names to use instead, best first; empty when nothing is close.
    #[must_use]
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }
}

impl std::fmt::Display for UnknownColormap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown colormap \"{}\"", self.name)?;
        match self.suggestions.as_slice() {
            [] => Ok(()),
            [only] => write!(f, "; did you mean \"{only}\"?"),
            [first, rest @ ..] => {
                write!(f, "; did you mean \"{first}\"")?;
                for s in rest {
                    write!(f, " or \"{s}\"")?;
                }
                write!(f, "?")
            }
        }
    }
}

impl std::error::Error for UnknownColormap {}

/// Levenshtein distance between `a` and `b`, by characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let next = (row[j] + 1)
                .min(row[j + 1] + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The forward (non-reversed) builtin colormaps by name.
fn base_colormap(name: &str) -> Option<LinearSegmentedColormap> {
    if let Some(vendor) = name.strip_prefix("misleading:") {
        return super::misleading::colormap(vendor);
    }
    match name {
        "viridis" => Some(viridis()),
        "gray" => Some(gray()),
        "magma" => Some(magma()),
        "inferno" => Some(inferno()),
        "plasma" => Some(plasma()),
        "cividis" => Some(cividis()),
        "RdBu" => Some(rdbu()),
        "coolwarm" => Some(coolwarm()),
        "cet_l01" => Some(cet_l01()),
        "cet_l03" | "fire" => Some(cet_l03()),
        "cet_l05" => Some(cet_l05()),
        "cet_l09" | "bgyw" => Some(cet_l09()),
        "cet_l10" => Some(cet_l10()),
        "cet_d01" => Some(cet_d01()),
        "cet_d04" => Some(cet_d04()),
        "cet_d07" => Some(cet_d07()),
        "cet_d11" => Some(cet_d11()),
        "cet_r2" => Some(cet_r2()),
        "cet_c1" => Some(cet_c1()),
        "cet_c2" => Some(cet_c2()),
        "cet_c3" => Some(cet_c3()),
        "cet_c5" => Some(cet_c5()),
        "cet_i1" => Some(cet_i1()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_name_resolves() {
        for name in NAMES {
            assert!(
                colormap(name).is_some(),
                "{name} is listed but does not resolve"
            );
        }
    }

    #[test]
    fn quarantined_names_suggest_both_forms() {
        let suggest = |name: &str| try_colormap(name).err().expect(name).suggestions().to_vec();
        assert_eq!(suggest("jet"), ["misleading:jet", "cet_r2"]);
        assert_eq!(suggest("rainbow"), ["misleading:rainbow", "cet_r2"]);
        assert_eq!(suggest("hot"), ["misleading:hot", "cet_l03"]);
        assert_eq!(suggest("hsv"), ["misleading:hsv", "cet_c1"]);
        assert_eq!(suggest("jet_r"), ["misleading:jet_r", "cet_r2_r"]);
        assert!(try_colormap("misleading:jet").is_ok());
        let err = try_colormap("jet").err().expect("jet is quarantined");
        assert_eq!(
            err.to_string(),
            r#"unknown colormap "jet"; did you mean "misleading:jet" or "cet_r2"?"#
        );
    }

    #[test]
    fn other_names_suggest_close_matches() {
        let suggest = |name: &str| try_colormap(name).err().expect(name).suggestions().to_vec();
        assert_eq!(suggest("virdis"), ["viridis"]);
        assert_eq!(suggest("rdbu"), ["RdBu"]);
        assert_eq!(suggest("magma_r_r"), ["magma_r"]);
        assert_eq!(suggest("Viridis_r"), ["viridis_r"]);
        assert!(suggest("does-not-exist").is_empty());
        assert_eq!(
            try_colormap("does-not-exist")
                .err()
                .expect("unknown")
                .to_string(),
            r#"unknown colormap "does-not-exist""#
        );
        assert!(try_colormap("viridis").is_ok());
    }

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} !~ {b}");
    }

    #[test]
    fn viridis_data_is_256() {
        assert_eq!(VIRIDIS_DATA.len(), 256);
    }

    #[test]
    fn viridis_endpoints_match_embedded() {
        let cm = viridis();
        let lo = cm.sample(0.0);
        let hi = cm.sample(1.0);
        let first = VIRIDIS_DATA[0];
        let last = VIRIDIS_DATA[255];
        approx(lo.r, first[0]);
        approx(lo.g, first[1]);
        approx(lo.b, first[2]);
        approx(hi.r, last[0]);
        approx(hi.g, last[1]);
        approx(hi.b, last[2]);
    }

    #[test]
    fn gray_endpoints() {
        let cm = gray();
        assert_eq!(cm.sample(0.0), Rgba::BLACK);
        assert_eq!(cm.sample(1.0), Rgba::WHITE);
        // The 256-entry LUT quantizes 0.5 to slot 128 (~0.502), so allow a
        // tolerance of one LUT step.
        let mid = cm.sample(0.5);
        let tol = 1.0 / 255.0;
        assert!((mid.r - 0.5).abs() < tol);
        assert!((mid.g - 0.5).abs() < tol);
        assert!((mid.b - 0.5).abs() < tol);
    }

    #[test]
    fn sample_clamps_out_of_range() {
        let cm = gray();
        assert_eq!(cm.sample(-1.0), cm.sample(0.0));
        assert_eq!(cm.sample(2.0), cm.sample(1.0));
    }

    #[test]
    fn listed_colormap_samples_slots() {
        let cm = ListedColormap::new(vec![Rgba::RED, Rgba::GREEN, Rgba::BLUE]);
        assert_eq!(cm.sample(0.0), Rgba::RED);
        assert_eq!(cm.sample(0.5), Rgba::GREEN);
        assert_eq!(cm.sample(1.0), Rgba::BLUE);
        // Out of range clamps.
        assert_eq!(cm.sample(-1.0), Rgba::RED);
        assert_eq!(cm.sample(5.0), Rgba::BLUE);
    }

    #[test]
    fn registry_resolves_builtins() {
        assert!(colormap("viridis").is_some());
        assert!(colormap("viridis_r").is_some());
        assert!(colormap("gray").is_some());
        assert!(colormap("gray_r").is_some());
        assert!(colormap("does-not-exist").is_none());
    }

    #[test]
    fn reversed_swaps_endpoints() {
        let cm = colormap("gray_r").unwrap();
        assert_eq!(cm.sample(0.0), Rgba::WHITE);
        assert_eq!(cm.sample(1.0), Rgba::BLACK);
    }

    #[test]
    fn registry_resolves_new_maps_and_reversals() {
        for name in ["magma", "inferno", "plasma", "cividis", "RdBu", "coolwarm"] {
            assert!(colormap(name).is_some(), "{name} must resolve");
            let reversed = format!("{name}_r");
            assert!(colormap(&reversed).is_some(), "{reversed} must resolve");
        }
        // `_r` on an unknown base stays unknown.
        assert!(colormap("nope_r").is_none());
    }

    #[test]
    fn registry_resolves_cet_maps_and_reversals() {
        for name in [
            "cet_l01", "cet_l03", "cet_l05", "cet_l09", "cet_l10", "cet_d01", "cet_d04", "cet_d07",
            "cet_d11", "cet_r2", "cet_c1", "cet_c2", "cet_c3", "cet_c5", "cet_i1", "fire", "bgyw",
        ] {
            assert!(colormap(name).is_some(), "{name} must resolve");
            let reversed = format!("{name}_r");
            assert!(colormap(&reversed).is_some(), "{reversed} must resolve");
        }
    }

    #[test]
    fn default_colormap_is_registered_under_default_name() {
        let by_name = colormap(DEFAULT_COLORMAP).expect("default name must resolve");
        let direct = default_colormap();
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert_eq!(by_name.sample(t), direct.sample(t));
        }
    }

    #[test]
    fn default_colormap_endpoints_match_cet_l09_data() {
        // CET-L09 runs dark blue (5, 0, 172) to near-white (249, 249, 249).
        let cm = default_colormap();
        assert_eq!(cm.sample(0.0).to_u8_array(), [5, 0, 172, 255]);
        assert_eq!(cm.sample(1.0).to_u8_array(), [249, 249, 249, 255]);
    }

    #[test]
    fn cyclic_cet_maps_close_their_loops() {
        // Cyclic maps match their endpoints (first-order continuity), so the
        // two ends must be within a couple of 8-bit steps per channel.
        for name in ["cet_c1", "cet_c2", "cet_c3", "cet_c5"] {
            let cm = colormap(name).unwrap();
            let a = cm.sample(0.0).to_u8_array();
            let b = cm.sample(1.0).to_u8_array();
            for i in 0..3 {
                assert!(
                    (i32::from(a[i]) - i32::from(b[i])).abs() <= 4,
                    "{name} endpoints should match: {a:?} vs {b:?}"
                );
            }
        }
    }

    #[test]
    fn isoluminant_map_has_low_lightness_range() {
        // CET-I1 is constant-lightness by design; its rec. 601 luma varies by
        // only a few percent across the map.
        let cm = colormap("cet_i1").unwrap();
        let luma = |t: f64| {
            let c = cm.sample(t);
            0.299 * c.r + 0.587 * c.g + 0.114 * c.b
        };
        let lumas: Vec<f64> = (0..=20).map(|i| luma(f64::from(i) / 20.0)).collect();
        let (min, max) = lumas
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        assert!(
            max - min < 0.12,
            "isoluminant map should hold its lightness: range {}",
            max - min
        );
    }

    #[test]
    fn listed_map_endpoints_match_embedded_data() {
        // Endpoints of a from_rgb_table map are the first/last table rows.
        let cases: [(&str, &[u8]); 4] = [
            ("magma", super::super::cmap_data::MAGMA_COMPACT),
            ("inferno", super::super::cmap_data::INFERNO_COMPACT),
            ("plasma", super::super::cmap_data::PLASMA_COMPACT),
            ("cividis", super::super::cmap_data::CIVIDIS_COMPACT),
        ];
        for (name, encoded) in cases {
            let table = super::super::cmap_data::decode_rgb_table(encoded);
            let lo = table[0];
            let hi = table[255];
            let cm = colormap(name).unwrap();
            let s0 = cm.sample(0.0);
            let s1 = cm.sample(1.0);
            approx(s0.r, lo[0]);
            approx(s0.g, lo[1]);
            approx(s0.b, lo[2]);
            approx(s1.r, hi[0]);
            approx(s1.g, hi[1]);
            approx(s1.b, hi[2]);
        }
    }

    #[test]
    fn compact_tables_decode_bit_exact() {
        fn fnv1a_f64_table(table: &[[f64; 3]]) -> u64 {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for row in table {
                for v in row {
                    for b in v.to_le_bytes() {
                        h ^= u64::from(b);
                        h = h.wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
            h
        }

        fn fnv1a_u8_table(table: &[[u8; 3]]) -> u64 {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for row in table {
                for &b in row {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
            }
            h
        }

        use super::super::cet_data::{self, decode_u8_table};
        use super::super::cmap_data::{self, decode_rgb_table};

        // Viridis decoded bytes must equal the public VIRIDIS_DATA slice bit-for-bit.
        let viridis_decoded = decode_rgb_table(cmap_data::VIRIDIS_COMPACT);
        assert_eq!(viridis_decoded.len(), VIRIDIS_DATA.len());
        for (i, (a, b)) in viridis_decoded.iter().zip(VIRIDIS_DATA.iter()).enumerate() {
            for c in 0..3 {
                assert_eq!(
                    a[c].to_bits(),
                    b[c].to_bits(),
                    "viridis row {i} channel {c} mismatch"
                );
            }
        }

        let rgb_expected: [(&str, &[u8], u64); 5] = [
            ("viridis", cmap_data::VIRIDIS_COMPACT, 0x2494_a4d5_0399_09e5),
            ("magma", cmap_data::MAGMA_COMPACT, 0x2143_9d05_84ff_2014),
            ("inferno", cmap_data::INFERNO_COMPACT, 0x9e6a_3aaa_cb24_c375),
            ("plasma", cmap_data::PLASMA_COMPACT, 0x5e60_bb5f_6785_7311),
            ("cividis", cmap_data::CIVIDIS_COMPACT, 0x56d4_8b53_3056_a8ee),
        ];
        for (name, encoded, expected_hash) in rgb_expected {
            let decoded = decode_rgb_table(encoded);
            assert_eq!(decoded.len(), 256, "{name} decoded length");
            assert_eq!(
                fnv1a_f64_table(&decoded),
                expected_hash,
                "{name} IEEE-754 bit hash mismatch"
            );
        }

        let cet_expected: [(&str, &[u8; 768], u64); 15] = [
            ("cet_l01", &cet_data::CET_L01, 0xd900_79d4_38bf_fe19),
            ("cet_l03", &cet_data::CET_L03, 0x3528_05ed_9b95_fd08),
            ("cet_l05", &cet_data::CET_L05, 0x0049_c16a_afd7_7c78),
            ("cet_l09", &cet_data::CET_L09, 0xc981_8803_6a44_84d7),
            ("cet_l10", &cet_data::CET_L10, 0xf9fb_a23f_80bf_7661),
            ("cet_d01", &cet_data::CET_D01, 0x5502_4d18_a9b9_789d),
            ("cet_d04", &cet_data::CET_D04, 0x4dee_7804_c7f4_e268),
            ("cet_d07", &cet_data::CET_D07, 0xf67e_7dec_0e70_0d02),
            ("cet_d11", &cet_data::CET_D11, 0x05a0_9f07_7be0_d928),
            ("cet_r2", &cet_data::CET_R2, 0xaac5_7d46_0c93_5f85),
            ("cet_c1", &cet_data::CET_C1, 0xa7ed_b347_427d_ae3f),
            ("cet_c2", &cet_data::CET_C2, 0xff81_23db_496d_9022),
            ("cet_c3", &cet_data::CET_C3, 0x478f_2fbd_d83e_ad23),
            ("cet_c5", &cet_data::CET_C5, 0x0e28_1e5f_5cd2_299e),
            ("cet_i1", &cet_data::CET_I1, 0xf161_3cf0_ae2b_82fb),
        ];
        for (name, encoded, expected_hash) in cet_expected {
            let decoded = decode_u8_table(encoded);
            assert_eq!(
                fnv1a_u8_table(&decoded),
                expected_hash,
                "{name} u8 table hash mismatch"
            );
        }
    }

    #[test]
    fn diverging_maps_have_near_white_midpoints_and_opposed_ends() {
        for name in ["RdBu", "coolwarm"] {
            let cm = colormap(name).unwrap();
            let mid = cm.sample(0.5);
            assert!(
                mid.r > 0.85 && mid.g > 0.85 && mid.b > 0.85,
                "{name} midpoint must be near-white, got ({}, {}, {})",
                mid.r,
                mid.g,
                mid.b
            );
            // One end warm (red-dominant), the other cool (blue-dominant).
            let (a, b) = (cm.sample(0.0), cm.sample(1.0));
            let (warm, cool) = if name == "RdBu" { (a, b) } else { (b, a) };
            assert!(warm.r > warm.b, "{name} warm end must be red-dominant");
            assert!(cool.b > cool.r, "{name} cool end must be blue-dominant");
        }
    }

    #[test]
    fn rdbu_r_matches_downstream_usage_direction() {
        // The heaviest downstream user maps RdBu_r: blue (negative) -> red
        // (positive), i.e. sample(0) blue-dominant.
        let cm = colormap("RdBu_r").unwrap();
        assert!(cm.sample(0.0).b > cm.sample(0.0).r);
        assert!(cm.sample(1.0).r > cm.sample(1.0).b);
    }

    #[test]
    fn coolwarm_endpoints_match_moreland_values() {
        let cm = colormap("coolwarm").unwrap();
        // First/last segment values from the embedded Moreland table.
        approx(cm.sample(0.0).r, 0.2298057);
        approx(cm.sample(0.0).b, 0.753683153);
        approx(cm.sample(1.0).r, 0.705673158);
        approx(cm.sample(1.0).b, 0.150232812);
    }
}
