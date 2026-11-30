// Each sample payload contains up to eight original PNG bytes (16-bit RGBA).
struct Pixel {
    clean_low: u32,
    clean_high: u32,
    lettered_low: u32,
    lettered_high: u32,
    covered: u32,
}
struct Tile {
    count: u32,
    pixels: array<Pixel>,
}
struct Count {
    changed: atomic<u32>,
    outside: atomic<u32>,
    first: atomic<u32>,
    covered: atomic<u32>,
}
@group(0) @binding(0) var<storage, read> tile: Tile;
@group(0) @binding(1) var<storage, read_write> counts: Count;

@compute @workgroup_size(64)
fn verify(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= tile.count {
        return;
    }
    let p = tile.pixels[i];
    if p.covered != 0u {
        atomicAdd(&counts.covered, 1u);
    }
    if p.clean_low != p.lettered_low || p.clean_high != p.lettered_high {
        atomicAdd(&counts.changed, 1u);
        if p.covered == 0u {
            atomicAdd(&counts.outside, 1u);
            atomicMin(&counts.first, i);
        }
    }
}
