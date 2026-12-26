//! A check over the shaders' sources, for tests alone. A choice (`a ? b : c`, `a && b`, `a || b`) works out both sides, so
//! `there ? buffer.Load(at) : 0` reads the buffer whatever `there` says; and a root view has no end: what lies past it is another
//! buffer's, or nobody's, which costs the card. So where such a read stands behind a choice its place has to be one that is there in
//! every case: a constant, or held within the buffer by `min`. Anything else is named below, with why it is good.
use std::path::Path;

/// Buffers bound by a descriptor's table, whose reads the card checks.
const CHECKED: [&str; 1] = ["occ"];
/// Reads whose place is good in every case, though it is no constant and has no `min` in it.
const GOOD: &[&str] = &[
    // The lists' heads, and the lists themselves: a pass has no more groups than whole rows of them, for which there is room.
    "sky.Load(LISTS_AT + k * 4)",
    "sky.Load(LIST_AT + nth * 4)",
    // (The rays' own, held within its 2,048 where the street has rays.)
    "sky.Load(LIST_OF_RAYS + LIST_RANK(nth) * 4)",
    // The probe is held within those there are, or is the first.
    "words.Load2((p * 64 + gi) * 8)",
    // Our own tree and what is kept in its buffer. A slot that is none lies just before the table there.
    "tree.Load(at + 52)",
    "tree.Load(at)",
    "tree.Load(at + 56 + (gi / 32) * 4)",
    "tree.Load(tree_own + 56)",
    "tree.Load(cache_slot(s) + 28)",
    "tree.Load(cache_slot(s) + f * 4)",
    "tree.Load(CACHE_PICKS + 16 + id.x * 4)",
    // (`figure_place` holds every number within the places.)
    "tree.Load(a + PLACE_SEEN)",
    "tree.Load(a + PLACE_LIT)",
    "tree.Load(a + PLACE_TIMES)",
    "tree.Load3(a + PLACE_LIGHT + f * 12)",
    "tree.Load3(figure_place(s) + PLACE_POINT)",
    "tree.Load(figure_place(other[i]) + PLACE_SEEN)",
    "tree.Load3(figure_place(other[j]) + PLACE_POINT)",
    // The rays' records: the pass has returned for a probe there is no room for.
    "hits.Load3(at)",
    "hits.Load(at + 24)",
    "hits.Load(at + 40)",
    // The place is the first where there is none.
    "words.Load4(at)",
    "words.Load3(at + 16)",
    // Returned before for a slot past the store.
    "wc_store.Load2(slot * WC_SLOT + 56)",
    // Sixty-four openings, and a thread for each.
    "portals.Load3(gi * 64 + 48)",
    // The slot is held within the kinds a line before.
    "kinds.Load(at & ~3u)",
    // A place of the air (`air_at`): its number is held within the grid's cells and the grid is one of the two, for every group there is.
    "sky.Load(at + 24)",
];

/// The source without its comments.
fn bare(text: &str) -> String {
    text.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}
/// The names of the raw buffers a source declares at a register. (One without is taken from the heap, whose views have an end.)
fn raw_buffers(text: &str) -> Vec<String> {
    let of = |at: usize| {
        let rest = text[at..].trim_start();
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        rest[name.len()..].trim_start().starts_with(':').then_some(name)
    };
    text.match_indices("ByteAddressBuffer").filter_map(|(at, kind)| of(at + kind.len())).collect()
}
/// Whether what stands at `at` is one side of a choice: `?`, `&&` or `||` before it in its own part of the statement, or in one about it.
fn behind_a_choice(text: &[u8], at: usize) -> bool {
    let (mut depth, mut another) = (0u32, false);
    for i in (0..at).rev() {
        match text[i] {
            b';' | b'{' | b'}' => return false,
            b')' | b']' => depth += 1,
            b'(' | b'[' if depth > 0 => depth -= 1,
            b'(' | b'[' => another = false,
            _ if depth > 0 || another => {}
            b',' => another = true,
            b'?' => return true,
            b'&' | b'|' if i > 0 && text[i - 1] == text[i] => return true,
            _ => {}
        }
    }
    false
}
/// Whether a read's place is made of constants alone: numbers, and names in capitals.
fn constant(read: &str) -> bool {
    let place = read.split_once('(').map_or("", |r| r.1);
    !place.chars().any(|c| c.is_ascii_lowercase())
}
/// The reads of `names` behind a choice, as written.
fn reads(text: &str, names: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (dot, _) in text.match_indices(".Load") {
        let start = text[..dot].rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
        let Some(open) = text[dot..].find('(').map(|i| dot + i) else { continue };
        if !names.iter().any(|n| *n == text[start..dot]) || !behind_a_choice(text.as_bytes(), start) {
            continue;
        }
        let mut depth = 0i32;
        let end = text[open..].char_indices().find_map(|(i, c)| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            (depth == 0).then_some(open + i + 1)
        });
        found.push(text[start..end.unwrap_or(text.len())].split_whitespace().collect::<Vec<_>>().join(" "));
    }
    found
}
fn sources(of: &Path, into: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(of).expect("a folder of shaders").flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|e| e == "hlsl" || e == "hlsli") {
            into.push((path.file_name().expect("a name").to_string_lossy().into_owned(), bare(&String::from_utf8_lossy(&std::fs::read(&path).expect("a shader")))));
        }
    }
}

#[test]
fn no_choice_reads_past_a_root_views_end() {
    // (Not those of `shaders/`: they are built as HLSL 2021, in which a choice between numbers works out one side alone.)
    let mut all = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    // (A name is declared in one file and read in those that take it in.)
    let mut names: Vec<String> = all.iter().flat_map(|(_, text)| raw_buffers(text)).filter(|n| !CHECKED.contains(&n.as_str())).collect();
    names.sort();
    names.dedup();
    assert!(all.len() > 15 && names.len() > 15, "{} shaders, {} buffers", all.len(), names.len());
    let mut bad = Vec::new();
    for (file, text) in &all {
        bad.extend(reads(text, &names).into_iter().filter(|r| !constant(r) && !r.contains("min(") && !GOOD.contains(&r.as_str())).map(|r| format!("{file}: {r}")));
    }
    assert!(bad.is_empty(), "read whatever the choice says, at a place that may not be there: hold it with min(), or use a branch:\n{}", bad.join("\n"));
}

#[test]
fn a_read_behind_a_choice_is_found() {
    let names = ["b".to_owned()];
    let of = |text: &str| reads(&bare(text), &names).len();
    assert_eq!(of("return off ? ~0u : b.Load(i * 4);"), 1);
    assert_eq!(of("bool s = i < n && b.Load(i * 4) != 0;"), 1);
    assert_eq!(of("float4 v = on ? float4(f(b.Load3(i)), 1) : 0;"), 1, "inside another call");
    assert_eq!(of("uint2 v = on\n ? b.Load2(i) // here\n : 0;"), 1, "over lines");
    assert_eq!(of("if (on && far) v = b.Load(i);"), 0, "a branch");
    assert_eq!(of("uint a = on ? 1 : 0, v = b.Load(i);"), 0, "another variable");
    assert_eq!(of("f(on ? 1 : 0, b.Load(i));"), 0, "another argument");
    assert_eq!(of("uint v = b.Load(on ? i : 0);"), 0, "a choice of the place");
    assert_eq!(of("// on ? b.Load(i) : 0\nv = c.Load(i);"), 0);
    assert!(constant("b.Load(HEAD_AT + 4 * 7)") && !constant("b.Load(HEAD_AT + i)"));
    assert_eq!(raw_buffers("RWByteAddressBuffer own : register(u2);\nByteAddressBuffer b = heap(3);"), ["own"]);
}
