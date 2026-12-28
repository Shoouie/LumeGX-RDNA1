// The flat fill (`LARP_SIMPLE_FLAT=1` with the simple light, `screenprobes/simple/flat.rs`): the probes' light from this
// frame's sky cube, the occupancy grid and fixed levels alone. No light is kept, by place or from the frame before, and
// none is read from the picture, so it cannot climb and does not go with the camera. Outdoors each way has the sky's light
// that way, times how open the place is; the rest is the ground's. A room has one even light, the same every way; at an
// opening that stands open it goes over into the light outside. Appended to `screenprobes.hlsl`, whose declarations it uses.

// The levels, in the scene's units (`flat.rs` gives FLAT_*): a room's own light, and what a room has of the ground's
// light outside; the street's own light by night; what the ground outside gives back.
static const float3 FLAT_WARM = float3(1.12, 0.98, 0.78);
static const float FLAT_GROUND = 0.3;
// How open a place is taken to be past the grid, and from where to where (metres from the camera) it goes over to that.
static const float FLAT_FAR = 0.7;
static const float2 FLAT_FAR_AT = float2(8, 14);
// How far into a room the light outside reaches from an opening, in metres.
static const float FLAT_JOIN = 2.5;

groupshared float2 flat_open[64];
groupshared uint flat_joined;
groupshared float3 flat_ground;
groupshared float flat_sky;

// How much of the sky a way this steep has where nothing stands near: along the ground it ends on what stands farther off.
float flat_up(float z) { return smoothstep(-0.05, 0.4, z); }

// How far the light outside has the surface at `s` (camera-relative, normal n) of a room, by opening `k`: by the way to
// the opening's nearest point, less where it lies beside the surface, and only as far as the grid has seen the opening free.
float flat_through(uint k, float3 s, float3 n, float3 e, int3 origin) {
    float4 c0 = asfloat(portals.Load4(k * 64));
    float3 a = asfloat(portals.Load3(k * 64 + 16)), far = asfloat(portals.Load3(k * 64 + 32));
    float3 b = c0.w >= 4 ? asfloat(portals.Load3(k * 64 + 48)) : far;
    float3 u = a - c0.xyz, v = b - c0.xyz, at = s + e - c0.xyz;
    float2 on = saturate(float2(dot(at, u) / max(dot(u, u), 1e-4), dot(at, v) / max(dot(v, v), 1e-4)));
    float d = length(at - u * on.x - v * on.y);
    if (!(d < FLAT_JOIN)) return 0;
    float free = 0;
    [unroll] for (uint i = 0; i < 4; i++) {
        float3 p = c0.xyz + u * (i & 1 ? 0.7 : 0.3) + v * (i & 2 ? 0.7 : 0.3);
        int cell = occ_at(int3(floor(p / occ_cell)), origin);
        free += cell >= 0 && occ.Load(max(cell, 0)) == OCC_EMPTY ? 0.25 : 0;
    }
    float3 to = 0.5 * (u + v) - at;
    float near = 1 - d / FLAT_JOIN;
    return near * near * free * smoothstep(0, 0.4, dot(n, to) / max(length(to), 1e-3));
}

// reach means in flat_probes: probes * 4
// reach flags in flat_probes: probes * 2
[numthreads(8, 8, 1)]
void flat_probes(uint3 gid : SV_GroupID, uint3 tid : SV_GroupThreadID, uint gi : SV_GroupIndex)
{
    // No return before the group's barriers.
    uint p = probe_of(gid);
    uint3 w = p < probes ? records.Load3(min(p, probes - 1) * 12) : uint3(0, asuint(-1.0), 0);
    float z = asfloat(w.y);
    bool active = z >= 0;
    float2 size = render_size();
    int2 pixel = int2(w.x & 0x1fff, (w.x >> 13) & 0x1fff);
    float3 n = unpack_normal(w.z);
    bool inside = has_stencil != 0 && (stencil[clamp(pixel, 0, int2(size) - 1)].g & stencil_bits) != 0;
    float3 surface = active ? position(basis(), pixel, z, size) : 0;
    bool grid_on = (g4_flags & G4_OCC) != 0;
    if (gi == 0) {
        flat_joined = 0;
        CubeLevels c = (CubeLevels)0;
        [branch] if (active) c = cube_levels();
        flat_ground = c.ground;
        flat_sky = c.sky;
    }
    GroupMemoryBarrierWithGroupSync();
    [branch] if (active && inside && grid_on && (g4_flags & G4_OPENINGS) != 0) {
        float3 e = eye();
        int3 origin = occ_origin();
        float most = 0;
        for (uint k = gi; k < portal_count; k += 64) most = max(most, flat_through(k, surface, n, e, origin));
        InterlockedMax(flat_joined, uint(saturate(most) * 65535));
    }
    GroupMemoryBarrierWithGroupSync();
    float joined = inside ? flat_joined / 65535.0 : 1;
    float3 dir = texel_direction(tid.xy, n);
    float up = flat_up(dir.z), weight = up * max(dot(dir, n), 0);
    float3 off = abs(surface);
    float past = smoothstep(FLAT_FAR_AT.x, FLAT_FAR_AT.y, max(off.x, max(off.y, off.z)));
    bool walks = active && joined > 0 && grid_on && past < 1;
    flat_open[gi] = 0;
    [branch] if (walks && weight > 0) {
        bool shut = occ_way(surface + n * (0.02 + 0.004 * z), n, dir) == OCC_WAY_BLOCKED;
        flat_open[gi] = float2(shut ? 0 : weight, weight);
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint a = 32; a > 0; a >>= 1) {
        if (gi < a) flat_open[gi] += flat_open[gi + a];
        GroupMemoryBarrierWithGroupSync();
    }
    float open = FLAT_FAR;
    if (walks && flat_open[0].y > 0) open = lerp(flat_open[0].x / flat_open[0].y, FLAT_FAR, past);
    float3 room = FLAT_ROOM * FLAT_WARM + FLAT_ROOM_DAY * flat_ground;
    float3 light = room;
    [branch] if (active && joined > 0) {
        float3 street = FLAT_STREET * FLAT_WARM + lerp(FLAT_GROUND * flat_ground, cube_held(dir, flat_sky), up * open);
        // (By stops: the light falls evenly to the eye.)
        light = joined < 1 ? exp2(lerp(log2(max(room, 1e-6)), log2(max(street, 1e-6)), joined)) : street;
    }
    float inv_k = asfloat(k_now.Load(4));
    light *= inv_k > 0 && inv_k < 1e20 ? inv_k : 0;
    light = all(abs(light) < 1e30) ? light : 0;
    uint2 at;
    if (active && atlas_at(p, tid.xy, at)) image[at] = e5(light);
    lights[gi] = float4(light, 1);
    GroupMemoryBarrierWithGroupSync();
    for (uint b = 32; b > 1; b >>= 1) {
        if (gi < b) lights[gi] += lights[gi + b];
        GroupMemoryBarrierWithGroupSync();
    }
    if (gi == 0 && active) {
        means.Store(p * 4, e5((lights[0].rgb + lights[1].rgb) / 64));
        uint old;
        flags.InterlockedOr((p / 2) * 4, 8u << (p & 1) * 16, old);
    }
}
