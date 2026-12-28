// The title's world probes filled by our rays (`LARP_SWRT_WORLD=1` with the title's light, `crate::swrtworld`; part of `swrt.hlsl`):
// 256 rays each, a few probes a frame, which its own program for them traces and without ray tracing says "nothing met" of. Here they
// go through our tree, and what they meet is written as the title's records say it (as `swrt_fill.hlsli` does for its cache); its own
// programs light them. Then a ray of ours that goes farther than the title's own would ends where the title's would, and takes its
// light from there: from the probes about its start, by its direction, as the title's program for rays that meet nothing does.
//
// A root signature of its own: the tree at u7 as in the rays' pass, the title's buffers in space 2.
ByteAddressBuffer world_list : register(t0, space2);    // the title's list: a cell (level in bits 29 to 31) and its tile; reach: max(WORLD_MOST, world_listed) * 8
ByteAddressBuffer world_grid : register(t1, space2);    // the frame's constants: the probes' grid, the camera's place at 944; reach: 0x734
ByteAddressBuffer world_args : register(t2, space2);    // the title's dispatch: eight groups a probe; reach: 4
ByteAddressBuffer world_cells : register(t3, space2);   // the word of each cell: its tile, its room, whether it lies in something; reach: max(title_entries, 1) * 4
RWByteAddressBuffer world_records : register(u0, space2); // reach: title_entries * 1536
RWByteAddressBuffer world_counts : register(u1, space2); // reach: title_entries * 4
RWByteAddressBuffer world_own : register(u2, space2);   // ours: `WORLD_*`, its head as `swrt_fill.hlsli` has it; reach: WORLD_HELD + (world_holds ? WORLD_HELD_SLOTS * WORLD_HELD_BYTES : 0)
RWByteAddressBuffer world_told : register(u3, space2); // reach: 0x58
RWByteAddressBuffer world_hits : register(u4, space2);  // our rooms' rays (`hits` of `swrt_title.hlsli`); reach: TITLE_COUNTS
RWBuffer<uint> world_marks : register(u5, space2);      // a byte a cell: frames it is asked for yet (the title has two, in turns)
RWBuffer<uint> world_marks_too : register(u6, space2);
RWTexture2D<float> world_far : register(u7, space2);    // the distances, tiles of eighteen with their border
Texture2D<float> world_depth : register(t4, space2);    // the same to read
Texture2D<uint> world_light : register(t5, space2);     // the light behind the title's filter, tiles as those

// reach tree in world_walk, world_settle, world_end: tree_bytes
// (The camera's rows, and a word a place of the volume.)
// reach world_list in world_smoke: 0x34
// reach world_records in world_smoke: SMOKE_MOST * 4
// reach world_hits in world_clear, world_walk, world_settle: world_marks_open ? 4096 * 32 : 0
// reach world_hits in world_mirror: 4096 * 32
// reach world_list in world_mirror: 0x34
// reach world_args in world_mirror: 12
// reach world_records in world_mirror: MIRROR_SPREAD + MIRROR_WIDE * MIRROR_HIGH * 16
static const uint WORLD_MOST = 128;                     // probes a frame
static const uint WORLD_TALLY = 12480;                  // four words a probe: hits (backs of walls in the high half), those in rooms, no answer, ~ the nearest
static const uint WORLD_RAYS = WORLD_TALLY + WORLD_MOST * 16;       // three words a ray: surface, room, how far
static const uint WORLD_TAGS = WORLD_RAYS + WORLD_MOST * 256 * 12;  // which cells hold light of ours: name, frame
static const uint WORLD_SETS = 4096;                    // of four each
static const uint WORLD_MARK = 8;
#ifdef STREET_RAYS
// Cells outdoors have ours too (`LARP_SWRT_STREET`): their count in the head.
static const uint WORLD_OUTDOORS = 44;
#endif
// In a ray's room: it went all the way and met nothing; and it went up.
static const uint WORLD_OPEN = 0x10000, WORLD_UP = 0x20000;
static const uint WORLD_SKY = 48;       // in the head: a room's rays that met the sky (`sky_above`)
static const uint WORLD_WALLED = 52;    // in the head: probes inside walls (`inside_known`)
static const uint WORLD_LISTED = 36, WORLD_ASKED = 40;   // counts, in the head: probes in the title's list, cells asked for (with repeats)
#define world_frame exit_frame

// A cell's middle, from the camera.
float3 world_place(uint level, int3 c) {
    uint2 n = world_grid.Load2(0x408);
    float4 mid = asfloat(world_grid.Load4(0x410 + level * 16));
    float high = asfloat(world_grid.Load(0x46c + level * 16));
    return mid.xyz + float3(mid.ww, high) * ((float3(c) + 0.5) / float3(n.xx, n.y) * 2 - 1);
}
uint3 world_cell(uint cell, out uint level) {
    level = cell >> 29;
    uint2 n = world_grid.Load2(0x408);
    uint at = cell & 0x0fffffff;
    return uint3(at / (n.x * n.y), at / n.y % n.x, at % n.y);
}
// A cell's name wherever the camera is: its place in the world counted in cells, and its level. (Two of one name are over 250 cells apart.)
uint world_name(uint level, float3 at) {
    uint2 n = world_grid.Load2(0x408);
    float3 size = 2 * float3(asfloat(world_grid.Load(0x41c + level * 16)).xx, asfloat(world_grid.Load(0x46c + level * 16))) / float3(n.xx, n.y);
    int3 c = int3(floor((at + asfloat(world_grid.Load3(944))) / size));
    return 1u << 31 | level << 28 | (c.x & 1023) << 18 | (c.y & 1023) << 8 | (c.z & 255);
}
uint world_set(uint name) { return WORLD_TAGS + (((name * 0x9e3779b1u) >> 20) & (WORLD_SETS - 1)) * 32; }
// Whether the light of cell `name` is what our rays met: the frame from which on, or 0.
bool world_ours(uint name) {
    uint at = world_set(name);
    [loop] for (uint k = 0; k < 4; k++) if (world_own.Load(at + k * 8) == name) return world_own.Load(at + k * 8 + 4) != 0;
    return false;
}
void world_tag(uint name, uint frame) {
    uint at = world_set(name), was;
    [loop] for (uint k = 0; k < 4; k++) {
        world_own.InterlockedCompareExchange(at + k * 8, 0, name, was);
        if (was == 0 || was == name) { world_own.Store(at + k * 8 + 4, frame); return; }
    }
    if (frame == 0) return;
    // (All four taken: the one longest without news gives its place.)
    uint oldest = 0, age = 0;
    [loop] for (k = 0; k < 4; k++) {
        uint a = world_frame - world_own.Load(at + k * 8 + 4);
        if (a > age) { age = a; oldest = k; }
    }
    world_own.Store2(at + oldest * 8, uint2(name, frame));
}

// The way of a probe's ray: its texel of sixteen by sixteen, moved by a number made of the cell's place in the world, to the bit as
// the title's programs work it out.
float3 world_way(float3 at, uint2 texel) {
    precise float3 whole = floor((at - 0.25) + asfloat(world_grid.Load3(944)));
    uint3 h = FILL_C + (asuint(whole) & 0xffffff) * FILL_K;
    uint a = mad24(16 * texel.x + texel.y, FILL_K, FILL_C);
    uint x = mad24(h.y, a, h.x), y = mad24(x, h.z, h.y), z = mad24(x, y, h.z), w = mad24(y, z, a);
    y ^= y >> 12;
    x = mad24(y, w >> 12 ^ w, x >> 12 ^ x);
    y = mad24(x, z >> 12 ^ z, y);
    float2 moved = (float2(uint2(x, y) & 0xffffff) / 16777216.0 - 0.5) * asfloat(world_told.Load(8));
    float2 p = (float2(texel) + 0.5 + moved) * 0.125 - 1;
    float d = 1 - abs(p.x) - abs(p.y), r = 1 - abs(d);
    float turn = r > 0 ? 0.7853982 * ((abs(p.y) - abs(p.x)) / r + 1) : 0, k = r * sqrt(2 - r * r);
    return float3((p.x < 0 ? -1 : 1) * abs(cos(turn)) * k, (p.y < 0 ? -1 : 1) * abs(sin(turn)) * k, (d < 0 ? -1 : 1) * abs(1 - r * r));
}
// And back: where in the picture (0 to 1) a way lies.
float2 world_texel(float3 d) {
    float r = sqrt(max(1 - abs(d.z), 0)), turn = any(d.xy != 0) ? atan2(abs(d.y), abs(d.x)) * 0.63661977 : 0;
    float2 p = float2((1 - turn) * r, turn * r);
    if (d.z < 0) p = 1 - p.yx;
    return float2(d.x < 0 ? -p.x : p.x, d.y < 0 ? -p.y : p.y) * 0.5 + 0.5;
}

[numthreads(64, 1, 1)]
void world_clear(uint3 id : SV_DispatchThreadID)
{
    if (id.x < WORLD_MOST) world_own.Store4(WORLD_TALLY + id.x * 16, 0);
}

[WaveSize(32)]
[numthreads(64, 1, 1)]
void world_walk(uint3 gid : SV_GroupID, uint gi : SV_GroupIndex)
{
    // (Four groups of ours a probe, of the title's eight.)
    uint nth = gid.x / 4, ray = (gid.x & 3) * 64 + gi, level;
    bool on = nth < min(world_args.Load(0) / 8, WORLD_MOST);
    uint2 item = world_list.Load2((on ? nth : 0) * 8);
    on = on && (item.y & 0xfff) < title_entries;
    item = on ? item : 0;
    uint root = tree.Load(0);
    float3 at = world_place(item.x >> 29, world_cell(item.x, level)), way = world_way(at, uint2(ray & 15, ray >> 4)), face;
    float3 from = at + asfloat(world_grid.Load3(944)) - asfloat(tree.Load3(16));
    float most = on && root != 0 ? tree_open(from, way) : 0, t = most;
    bool met = tree_walk(gi, most > 0, root, from, way, false, t, face);
    uint room = met ? tree.Load(tree_own + 56) & 0x1fff : 0;
    uint surface = met ? title_surface(face) : 0;
    [branch] if (cloth_behind) surface = cloth_lit(surface, face, at + asfloat(world_grid.Load3(944)), ray, 16);
    bool unknown = on && !met && most < asfloat(tree.Load(28)), numbered = met && fill_numbered(room);
    uint4 tally = uint4(WaveActiveCountBits(met) | WaveActiveCountBits(met && title_from_within) << 16, WaveActiveCountBits(numbered), WaveActiveCountBits(unknown), WaveActiveMax(numbered ? ~(f32tof16(t) << 16 | room) : 0));
    if (!on) return;
    if (!met && !unknown && most > 0) room = WORLD_OPEN | (way.z > SKY_LEAST ? WORLD_UP : 0);
    world_own.Store3(WORLD_RAYS + (nth * 256 + ray) * 12, uint3(surface, room, asuint(met ? t : max(most, 0.05))));
    if (WaveIsFirstLane()) {
        uint was, to = WORLD_TALLY + nth * 16;
        world_own.InterlockedAdd(to, tally.x, was);
        world_own.InterlockedAdd(to + 4, tally.y, was);
        world_own.InterlockedAdd(to + 8, tally.z, was);
        world_own.InterlockedMax(to + 12, tally.w, was);
    }
}

[numthreads(64, 1, 1)]
void world_settle(uint3 gid : SV_GroupID, uint gi : SV_GroupIndex)
{
    uint nth = gid.x / 4, ray = (gid.x & 3) * 64 + gi, probes_now = min(world_args.Load(0) / 8, WORLD_MOST), was;
    if (nth == 0 && ray == 0) {
        world_own.Store(FILL_PROBES, probes_now);
        world_own.InterlockedAdd(WORLD_LISTED, world_args.Load(0) / 8, was);
    }
    if (nth >= probes_now) return;
    uint2 item = world_list.Load2(nth * 8);
    uint tile = item.y & 0xfff, level;
    if (tile >= title_entries) {
        if (ray == 0) world_own.Store3(FILL_ROWS + nth * 12, 0);
        return;
    }
    uint4 tally = world_own.Load4(WORLD_TALLY + nth * 16);
    uint nearest = ~tally.w, backs = tally.x >> 16;
    tally.x &= 0xffff;
    // A room's by the title's own rule: half of its rays end on things of rooms; and only where the tree is whole. Of a probe outdoors
    // or half seen the title's own word stands, and no ray of ours asks it.
    bool walled = inside_known && backs >= 64 && tally.z <= 32, inside = tally.y >= 128 && tally.z <= 32 && !walled;
#ifdef STREET_RAYS
    // Outdoors by night every one that stands where our tree reaches. (Of its room nothing is told: the title finds none.)
    uint its_level;
    uint3 its_cell = world_cell(item.x, its_level);
    bool outdoors = !walled && asfloat(tree.Load(STREET_NIGHT)) > 0 && tally.y < 128 && tally.z <= 32 && length(world_place(item.x >> 29, its_cell)) < asfloat(tree.Load(12));
    if (ray == 0) {
        world_own.Store3(FILL_ROWS + nth * 12, uint3(tile, inside ? tally.y : 0, nearest));
        if (outdoors) world_own.InterlockedAdd(WORLD_OUTDOORS, 1, was);
    }
    bool sky = inside;
    inside = inside || outdoors;
    if (ray == 0) {
#else
    bool sky = inside;
    if (ray == 0) {
        world_own.Store3(FILL_ROWS + nth * 12, uint3(tile, inside ? tally.y : 0, nearest));
#endif
        world_tag(world_name(item.x >> 29, world_place(item.x >> 29, world_cell(item.x, level))), inside ? max(world_frame, 1u) : 0);
        world_own.InterlockedAdd(FILL_COUNTS, 1, was);
        // (512: the higher digit in the title's count.)
        if (walled) {
            world_counts.InterlockedAdd(tile * 4, backs * 512 + tally.x - backs, was);
            world_own.InterlockedAdd(WORLD_WALLED, 1, was);
        } else if (inside) {
            world_own.InterlockedAdd(FILL_COUNTS + 4, 1, was);
            world_own.InterlockedAdd(FILL_COUNTS + 8, tally.x, was);
            world_own.InterlockedAdd(FILL_COUNTS + 12, 256 - tally.x - tally.z, was);
            world_counts.InterlockedAdd(tile * 4, tally.x, was);
        } else if (tally.y >= 128) world_own.InterlockedAdd(FILL_COUNTS + 16, 1, was);
        // (The sun at a hit from the cascades, as for the cache: these are the same constants.)
        if (nth == 0) {
            if (sun_ours) world_told.InterlockedOr(0x54, 1u << 28, was);
            else world_told.InterlockedAnd(0x54, ~(1u << 28), was);
        }
    }
    if (!inside) return;
    uint3 r = world_own.Load3(WORLD_RAYS + (nth * 256 + ray) * 12);
#ifdef STREET_RAYS
    if (outdoors) {
        // What leaves the tree has met the sky, as the title's own record and distance of such a ray say it; a thing in no known room
        // stands outdoors.
        if ((r.y & WORLD_OPEN) != 0) r = uint3(0xffff0000u, 0, asuint(10000.0));
        else if (r.y >= NO_ROOM) r.y = 0;
    }
#endif
    // A ray that leaves the tree is dark, no sky: its record says no surface and its distance is the tree's end. (But for those up from
    // well inside it, with `sky_above`.)
    uint of;
    sky = sky && sky_from(world_place(item.x >> 29, world_cell(item.x, of)) + asfloat(world_grid.Load3(944)) - asfloat(tree.Load3(16)));
    if (sky && (r.y & WORLD_UP) != 0) {
        r = uint3(0xffff0000u, 0, asuint(10000.0));
        world_own.InterlockedAdd(WORLD_SKY, 1, was);
    }
    r.y &= 0x1fff;
    if ((ray & 1) == 0) {
        uint3 s = world_own.Load3(WORLD_RAYS + (nth * 256 + ray + 1) * 12);
#ifdef STREET_RAYS
        if (outdoors && (s.y & WORLD_OPEN) != 0) s.xy = uint2(0xffff0000u, 0);
        else if (outdoors && s.y >= NO_ROOM) s.y = 0;
#endif
        if (sky && (s.y & WORLD_UP) != 0) s.xy = uint2(0xffff0000u, 0);
        s.y &= 0x1fff;
        uint a = r.y == NO_ROOM ? nearest & 0x1fff : r.y, b = s.y == NO_ROOM ? nearest & 0x1fff : s.y;
        uint2 q = uint2((a & 63) | a >> 6 << 8, (b & 63) | b >> 6 << 8);
        world_records.Store3(tile * 1536 + ray * 6, uint3(r.x, q.x | s.x << 16, s.x >> 16 | q.y << 16));
    }
    uint2 c = uint2(ray & 15, ray >> 4), corner = uint2(tile & 127, tile >> 7) * 18;
    float away = asfloat(r.z);
    world_far[corner + 1 + c] = away;
    bool left = c.x == 0, right = c.x == 15, top = c.y == 0, low = c.y == 15;
    if (left || right) world_far[corner + uint2(left ? 0 : 17, 16 - c.y)] = away;
    if (top || low) world_far[corner + uint2(16 - c.x, top ? 0 : 17)] = away;
    if ((left || right) && (top || low)) world_far[corner + uint2(left ? 17 : 0, top ? 17 : 0)] = away;
}

// The finest level about a place (from the camera); as many as there are where it lies in none.
uint world_level(float3 p, uint levels) {
    uint level = 0;
    [loop] for (; level < levels; level++) {
        float4 mid = asfloat(world_grid.Load4(0x410 + level * 16));
        if (all(abs(p - mid.xyz) <= float3(mid.ww, asfloat(world_grid.Load(0x46c + level * 16))))) break;
    }
    return level;
}
float3 world_spot(float3 p, uint level, uint2 n) {
    float4 mid = asfloat(world_grid.Load4(0x410 + level * 16));
    return ((p - mid.xyz) / float3(mid.ww, asfloat(world_grid.Load(0x46c + level * 16))) * 0.5 + 0.5) * float3(n.xx, n.y) - 0.5;
}
uint world_word(int3 c, uint level, uint2 n) {
    // (Both sides of a choice are worked out, and the table is read without a check of its bounds: outside, its first word.)
    bool off = any(c < 0) || any(c >= int3(n.xx, n.y));
    uint at = off ? 0 : uint(c.z + int(n.y) * (c.y + int(n.x) * (c.x + int(n.x * level)))), w = world_cells.Load(min(at, max(title_entries, 1u) - 1) * 4);
    return off ? ~0u : w;
}

groupshared float3 world_ways[64];

// Our rooms' rays, over their records before they are lit: one that goes farther than the title's own ends there (code 4).
[numthreads(64, 1, 1)]
void world_end(uint3 gid : SV_GroupID, uint gi : SV_GroupIndex)
{
    uint nth = probe_of(gid);
    if (nth >= TITLE_PROBES) return;
    uint at = (nth * 64 + gi) * TITLE_RAY, code = world_hits.Load(at + 36), was;
    float4 a = asfloat(world_hits.Load4(at));
    float3 b = asfloat(world_hits.Load3(at + 16)), from = a.xyz, way = float3(a.w, b.xy);
#ifdef STREET_RAYS
    bool street = code >= 5;
    world_ways[gi] = code == 1 || code == 2 || street ? way : 0;
#else
    world_ways[gi] = code == 1 || code == 2 ? way : 0;
#endif
    GroupMemoryBarrierWithGroupSync();
    // (The probe's normal: its rays lie evenly about it.)
    float3 normal = 0;
    [loop] for (uint i = 0; i < 64; i++) normal += world_ways[i];
    if (dot(normal, normal) < 1e-6) return;
    normal = normalize(normal);
    uint2 n = world_grid.Load2(0x408);
    uint levels = min(world_grid.Load(0x72c), 5u), start = world_level(from, levels);
    if (start >= levels) return;
    // The cells about the probe, asked for as the title's own rays do.
    if (gi < 8) {
        int3 c = int3(floor(world_spot(from, start, n))) + int3(gi >> 2, gi >> 1 & 1, gi & 1);
        if (all(c >= 0) && all(c < int3(n.xx, n.y)) && dot(world_place(start, c) - from, normal) > 0) {
            uint cell = c.z + n.y * (c.y + n.x * (c.x + n.x * start));
            world_marks[cell] = WORLD_MARK;
            world_marks_too[cell] = WORLD_MARK;
            world_own.InterlockedAdd(WORLD_ASKED, 1, was);
        }
    }
#ifdef STREET_RAYS
    if (code != 1 && code != 2 && code != 5 && code != 6) return;
#else
    if (code != 1 && code != 2) return;
#endif
    float size = asfloat(world_grid.Load(0x41c + start * 16)) / n.x, most = 6.928203 * size;
    if (most >= asfloat(tree.Load(28)) || b.z <= most) return;
    world_own.InterlockedAdd(FILL_COUNTS + 20, 1, was);
    // The texel the ray's way lies in: the title takes that one, unmixed.
    uint2 texel = 1 + min(uint2(world_texel(way) * 16), 15u);
    float4 sum = 0;
    // From the probes about the start; where none of them counts, from those about a place farther along.
    [loop] for (uint turn = 0; turn < 2 && sum.w == 0; turn++) {
        float3 p = turn == 0 ? from : from + way * size * 1.7320508, seen_from = turn == 0 ? from + way * size : p;
        uint level = world_level(p, levels);
        if (level >= levels) break;
        float3 spot = world_spot(p, level, n), share = frac(spot);
        [loop] for (i = 0; i < 8; i++) {
            int3 off = int3(i >> 2, i >> 1 & 1, i & 1), c = int3(floor(spot)) + off;
            uint w = world_word(c, level, n), its = w >> 17 & 0xfff, tile = w & 0x1ffff;
            // (A room's ray takes those of rooms: of any, but none without a number.)
#ifdef STREET_RAYS
            // (And one outdoors those of no room.)
            if (w == ~0u || (w >> 29 & 1) != 0 || ((w >> 31) != 0 || its == 0) != street || tile >= 4096) continue;
#else
            if (w == ~0u || (w >> 29 & 5) != 0 || its == 0 || tile >= 4096) continue;
#endif
            float3 x = world_place(level, c), to = x - seen_from, dir = x - p;
            if (!world_ours(world_name(level, x))) continue;
            float far = length(to), facing = max(dot(dir, normal) * rsqrt(max(dot(dir, dir), 1e-12)), 0);
            float2 v = world_texel(-to / max(far, 1e-6)) * 16 + 0.5;
            uint2 v0 = min(uint2(v), 16u), corner = uint2(tile & 127, tile >> 7) * 18;
            float2 vp = v - v0;
            float seen = lerp(lerp(float(world_depth[corner + v0] >= far), float(world_depth[corner + v0 + uint2(1, 0)] >= far), vp.x),
                              lerp(float(world_depth[corner + v0 + uint2(0, 1)] >= far), float(world_depth[corner + v0 + 1] >= far), vp.x), vp.y);
            float weight = seen * facing;
            weight = weight < 0.2 ? 25 * weight * weight * weight : weight;
            float3 trio = lerp(1 - share, share, float3(off));
            weight *= trio.x * trio.y * trio.z;
            if (weight <= 0) continue;
            float3 light = un_e5(world_light[corner + texel]);
            sum += float4(light, 1) * weight;
        }
    }
    if (sum.w <= 0) return;
    float3 light = sum.xyz / sum.w;
    world_own.InterlockedAdd(FILL_COUNTS + 24, 1, was);
    world_own.InterlockedAdd(FILL_COUNTS + 28, uint(min(dot(light, LUMA), 16.0) * 65536 + 0.5), was);
    world_hits.Store3(at, asuint(light));
#ifdef STREET_RAYS
    world_hits.Store4(at + 24, uint4(asuint(10000.0), 0, 0, street ? 7 : 4));
#else
    world_hits.Store4(at + 24, uint4(asuint(10000.0), 0, 0, 4));
#endif
    world_hits.Store(at + 40, asuint(most));
}
