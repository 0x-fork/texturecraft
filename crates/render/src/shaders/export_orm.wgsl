struct Params {
    width: u32,
    height: u32,
    background: u32,
    flags: u32,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> channels: array<u32>;
@group(0) @binding(2) var<storage, read> baked: array<f32>;
@group(0) @binding(3) var<storage, read> sources: array<u32>;
@group(0) @binding(4) var<storage, read_write> rgb: array<u32>;

fn byte(value: f32) -> u32 {
    return u32(clamp(value, 0.0, 1.0) * 255.0 + 0.5);
}

// Three tile-table words per 64x64 tile. A zero offset means an unallocated channel tile.
fn scalar(source: u32, channel: u32, default_value: f32) -> f32 {
    let x = source % p.width;
    let y = source / p.width;
    let tiles_x = (p.width + 63u) / 64u;
    let base = channels[3u * ((y / 64u) * tiles_x + x / 64u) + channel];
    if base == 0u { return default_value; }
    let texel = (y % 64u) * 64u + x % 64u;
    let word = channels[base + texel / 2u];
    return f32((word >> ((texel % 2u) * 16u)) & 65535u) * (1.0 / 65535.0);
}

fn pixel(index: u32) -> u32 {
    var source = index;
    if (p.flags & 2u) != 0u {
        if (sources[index / 32u] & (1u << (index % 32u))) == 0u { return p.background; }
    } else {
        source = sources[index];
    }
    if source == 0xffffffffu { return p.background; }
    var occlusion = scalar(source, 0u, 1.0);
    if (p.flags & 1u) != 0u { occlusion *= baked[source]; }
    return byte(occlusion) | (byte(scalar(source, 1u, 0.5)) << 8u) | (byte(scalar(source, 2u, 0.0)) << 16u);
}

// Four RGB8 texels occupy three storage words, with no row padding to remove on the CPU.
@compute @workgroup_size(64)
fn pack(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let block = id.x + id.y * groups.x * 64u;
    let start = block * 4u;
    if start >= p.width * p.height { return; }
    let a = pixel(start);
    let b = pixel(start + 1u);
    let c = pixel(start + 2u);
    let d = pixel(start + 3u);
    rgb[3u * block] = a | (b << 24u);
    rgb[3u * block + 1u] = (b >> 8u) | (c << 16u);
    rgb[3u * block + 2u] = (c >> 16u) | (d << 8u);
}
