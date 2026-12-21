//! Casing images for `cogs`, one per color in the order of `cogs::COLORS`.
use crate::cogs::Casing;

macro_rules! casing {
    ($id:literal, $x:literal, $y:literal, $pair:literal) => {
        Casing {
            id: $id,
            glass: [$x, $y],
            pair: $pair,
            images: [
                include_bytes!(concat!("../assets/cogs/", $id, "-ff5833.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-eecd44.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-50ba67.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-236959.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-5dc8de.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-0d6dff.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-8d8fe9.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-e170df.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-c40075.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-aa5437.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-a1a09e.webp")),
                include_bytes!(concat!("../assets/cogs/", $id, "-4f4f4d.webp")),
            ],
        }
    };
}

pub static CASINGS: [Casing; 24] = [
    casing!("d3-g01", 0.16797, 0.33398, true),
    casing!("d3-g02", 0.16797, 0.35547, true),
    casing!("d3-g13", 0.25000, 0.41797, false),
    casing!("d3-g11b", 0.33398, 0.50195, false),
    casing!("d3-g03", 0.33398, 0.37500, false),
    casing!("d3-g12", 0.16797, 0.33398, false),
    casing!("d3-n05-2e", 0.16797, 0.33398, true),
    casing!("d3-n07", 0.16797, 0.35547, true),
    casing!("d3-p01", 0.16797, 0.35547, true),
    casing!("d3-p02", 0.16797, 0.39648, true),
    casing!("d3-p03c", 0.10547, 0.33398, true),
    casing!("d3-p04", 0.33398, 0.33398, false),
    casing!("d3-p05", 0.20898, 0.33398, false),
    casing!("d3-p07", 0.33398, 0.41797, false),
    casing!("d3-p09", 0.33398, 0.36523, false),
    casing!("d3-r3-03", 0.12500, 0.41797, true),
    casing!("d3-r3-04b", 0.16797, 0.33398, true),
    casing!("d3-r3-05", 0.16797, 0.33398, true),
    casing!("d3-r3-06", 0.16797, 0.35547, true),
    casing!("d3-r3-07", 0.45898, 0.33398, false),
    casing!("d3-r3-08", 0.33398, 0.33398, false),
    casing!("d3-r3-13", 0.14648, 0.33398, false),
    casing!("d3-r3-16", 0.16797, 0.41797, true),
    casing!("d3-r6-t04", 0.29297, 0.35547, false),
];
