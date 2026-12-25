//! The generated Vulkan layouts (D1160) against the C compiler's: every
//! member of every structure is in the table, at both of its offsets, as the
//! same bytes only when it has one size.

use std::collections::{HashMap, HashSet};

use nt_types::vulkan::x86::{BY_STYPE, Field, Kind, LAYOUTS, PLANS, Plan, UNCONVERTED, UNIONS, Union, by_name, passes};
use nt_types::vulkan::{COMMANDS, Command, EXTENSIONS, Origin, Ret, command_index, extension, structure};

struct Member {
    name: &'static str,
    ty: &'static str,
    /// (offset, size), x86 then x86-64.
    x86: (u32, u32),
    x64: (u32, u32),
}

struct Compiled {
    size: (u32, u32),
    members: Vec<Member>,
}

fn compiled() -> HashMap<&'static str, Compiled> {
    let pair = |s: &str| {
        let (a, b) = s.split_once('+').unwrap();
        (a.parse().unwrap(), b.parse().unwrap())
    };
    include_str!("data/vulkan-layouts.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split(' ');
            let name = w.next().unwrap();
            let size = (w.next().unwrap().parse().unwrap(), w.next().unwrap().parse().unwrap());
            let members = w
                .map(|m| {
                    let p: Vec<&str> = m.split(':').collect();
                    Member { name: p[0], ty: p[1], x86: pair(p[2]), x64: pair(p[3]) }
                })
                .collect();
            (name, Compiled { size, members })
        })
        .collect()
}

fn union(name: &str) -> Option<&'static Union> {
    UNIONS.iter().find(|u| u.name == name)
}

/// Whether the union is one the converter reads a single member of.
fn one_member(name: &str) -> bool {
    name.starts_with("VkDeviceOrHostAddress")
}

/// A structure with two layouts, whose members are in line in its parent's.
fn embedded(all: &HashMap<&str, Compiled>, ty: &str) -> bool {
    let two = |c: &Compiled| c.size.0 != c.size.1 || c.members.iter().any(|m| m.x86 != m.x64 || m.ty == "*");
    union(ty).is_none() && !one_member(ty) && all.get(ty).is_some_and(two)
}

/// Each member found among `fields`; the fields that are not plain bytes are
/// marked in `seen`.
fn check(
    all: &HashMap<&str, Compiled>,
    path: &str,
    members: &[Member],
    fields: &[Field],
    base: (u32, u32),
    seen: &mut HashSet<u16>,
) {
    for m in members {
        let path = format!("{path}.{}", m.name);
        let (at32, at64) = (base.0 + m.x86.0, base.1 + m.x64.0);
        if embedded(all, m.ty) {
            check(all, &path, &all[m.ty].members, fields, (at32, at64), seen);
            continue;
        }
        let plain = fields.iter().any(|f| match f.kind {
            Kind::Same(n) => {
                let (n, a, b) = (u32::from(n), u32::from(f.at32), u32::from(f.at64));
                at32 >= a && at32 + m.x86.1 <= a + n && at64.wrapping_sub(b) == at32 - a && m.x86.1 == m.x64.1
            }
            _ => false,
        });
        if plain {
            assert!(m.ty != "*" && union(m.ty).is_none() && !one_member(m.ty), "{path}: taken for plain bytes");
            continue;
        }
        let f = fields.iter().find(|f| {
            (u32::from(f.at32), u32::from(f.at64)) == (at32, at64)
                && !matches!(f.kind, Kind::Same(_) | Kind::Union { .. })
                || matches!(f.kind, Kind::Union { .. }) && union(m.ty).is_some() && u32::from(f.at32) == at32
        });
        let f = f.unwrap_or_else(|| panic!("{path}: not in the table at {at32} and {at64}"));
        let sizes = (m.x86.1, m.x64.1);
        match f.kind {
            Kind::Object { .. } => assert_eq!(sizes, (8, 8), "{path}"),
            Kind::HostAddress => assert!(one_member(m.ty) && sizes == (8, 8), "{path}"),
            Kind::Dispatchables { max, .. } => assert_eq!(sizes, (4 * u32::from(max), 8 * u32::from(max)), "{path}"),
            Kind::Union { index, .. } => {
                let u = &UNIONS[usize::from(index)];
                assert_eq!((u.name, u.size32, u.size64), (m.ty, sizes.0, sizes.1), "{path}");
            }
            Kind::Refused if one_member(m.ty) => {}
            k => {
                assert_eq!(sizes, (4, 8), "{path}: {k:?}");
                let pointer = matches!(k, Kind::Next | Kind::Name | Kind::Pointer { .. });
                assert!(!pointer || m.ty == "*", "{path}: {k:?}");
            }
        }
        seen.insert(f.at32);
    }
}

#[test]
fn the_tables_agree_with_the_compiler() {
    let all = compiled();
    for l in LAYOUTS {
        let c = &all[l.name];
        assert_eq!((l.size32, l.size64), c.size, "{}", l.name);
        let mut seen = HashSet::new();
        // `pValues` is a choice of its own there.
        if l.name == "VkLayerSettingEXT" {
            continue;
        }
        check(&all, l.name, &c.members, l.fields, (0, 0), &mut seen);
        for f in l.fields.iter().filter(|f| !matches!(f.kind, Kind::Same(_))) {
            assert!(seen.contains(&f.at32), "{}: nothing at {}", l.name, f.at32);
        }
    }
    for u in UNIONS.iter().filter(|u| u.name != "VkLayerSettingEXT") {
        let c = &all[u.name];
        assert_eq!((u.size32, u.size64), c.size, "{}", u.name);
        let picked = u.variants.iter().filter(|v| !v.when.is_empty()).count();
        assert_eq!(c.members.len(), picked, "{}", u.name);
        for (m, v) in c.members.iter().zip(u.variants) {
            check(&all, u.name, std::slice::from_ref(m), v.fields, (0, 0), &mut HashSet::new());
        }
    }
}

/// What is not in the tables is handed to the driver as it is.
#[test]
fn everything_else_is_the_same_in_both() {
    let all = compiled();
    // The structures that are only ever embedded are checked in their parents.
    let inside: HashSet<&str> = all
        .values()
        .flat_map(|c| c.members.iter().map(|m| m.ty))
        .filter(|ty| embedded(&all, ty) && by_name(ty).is_none())
        .collect();
    assert!(inside.contains("VkGeometryDataNV") && inside.len() < 20, "{inside:?}");
    let mut n = 0;
    for (name, c) in &all {
        let name = *name;
        if by_name(name).is_some() || inside.contains(name) || union(name).is_some() || one_member(name) {
            continue;
        }
        // Nothing is one: a pointer to it is a chain.
        if name == "VkBaseOutStructure" {
            continue;
        }
        assert_eq!(c.size.0, c.size.1, "{name}");
        for m in &c.members {
            assert_eq!(m.x86, m.x64, "{name}.{}", m.name);
            assert_ne!(m.ty, "*", "{name}.{}", m.name);
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
}

#[test]
fn stypes_lead_to_the_registrys_structures() {
    assert!(BY_STYPE.windows(2).all(|w| w[0].0 < w[1].0));
    for &(stype, index) in BY_STYPE {
        let (l, s) = (&LAYOUTS[usize::from(index)], structure(stype).unwrap());
        assert_eq!((l.name, l.size64), (s.name, s.size));
        assert_eq!((l.fields[0].at32, l.fields[0].kind), (0, Kind::Same(4)), "{}: sType", l.name);
        assert_eq!((l.fields[1].at32, l.fields[1].at64, l.fields[1].kind), (4, 8, Kind::Next), "{}", l.name);
    }
}

/// A command's parameter as `vulkan-commands.txt` has it.
struct Parameter {
    ty: &'static str,
    stars: usize,
    /// Its size, and that of what it points to, on x86 and x86-64.
    size: (u32, u32),
    behind: (u32, u32),
}

/// Every command of the registry with its parameters; `None` for one that is
/// not converted.
fn commands() -> Vec<(&'static str, Option<Vec<Parameter>>)> {
    let pair = |s: &str| {
        let (a, b) = s.split_once('+').unwrap();
        (a.parse().unwrap(), b.parse().unwrap())
    };
    lines(include_str!("data/vulkan-commands.txt"))
        .map(|l| {
            let (name, rest) = l.split_once(' ').unwrap_or((l, ""));
            let parameter = |w: &'static str| {
                let p: Vec<&str> = w.split(':').collect();
                let ty = p[0].trim_end_matches('*');
                Parameter { ty, stars: p[0].len() - ty.len(), size: pair(p[1]), behind: pair(p[2]) }
            };
            (name, (rest != "-").then(|| rest.split_whitespace().map(parameter).collect()))
        })
        .collect()
}

/// Which commands need nothing but their first handle converted, by the types
/// of their parameters and the C compiler's layouts, for every command.
#[test]
fn a_command_passes_when_its_types_are_the_same() {
    let all = compiled();
    // The same bytes, without a pointer in them.
    fn same(all: &HashMap<&str, Compiled>, ty: &str) -> bool {
        all.get(ty).is_none_or(|c| {
            c.size.0 == c.size.1 && c.members.iter().all(|m| m.x86 == m.x64 && m.ty != "*" && same(all, m.ty))
        })
    }
    const DISPATCHABLE: [&str; 5] = ["VkInstance", "VkPhysicalDevice", "VkDevice", "VkQueue", "VkCommandBuffer"];
    let commands = commands();
    assert_eq!(commands.len(), COMMANDS.len());
    let mut n = 0;
    for (i, (c, (name, parameters))) in COMMANDS.iter().zip(&commands).enumerate() {
        assert_eq!(c.name, *name);
        let Some(parameters) = parameters else {
            assert_eq!(PLANS[i], Plan::Unconverted, "{name}");
            continue;
        };
        assert_eq!(parameters.len(), usize::from(c.params), "{name}");
        let passing = |(k, p): (usize, &Parameter)| match p.stars {
            0 if DISPATCHABLE.contains(&p.ty) => k == 0,
            0 => p.size.0 == p.size.1,
            // It is NULL for the driver.
            1 if p.ty == "VkAllocationCallbacks" => true,
            1 => p.behind.0 == p.behind.1 && same(&all, p.ty),
            _ => false,
        };
        // A handle of the kind that another argument names may be one of the
        // dispatchable ones.
        let object = parameters.iter().any(|p| p.stars == 0 && p.ty.ends_with("ObjectType"));
        let expected = c.ret != Ret::Ptr && !object && parameters.iter().enumerate().all(passing);
        assert_eq!(passes(i as u16), expected, "{name}");
        n += usize::from(expected);

        // A `VkDeferredOperationKHR` is for deferring, but for the commands of
        // the operation itself.
        let own = extension_of(c).contains(&"VK_KHR_deferred_host_operations");
        for (k, _) in parameters.iter().enumerate().filter(|(_, p)| p.ty == "VkDeferredOperationKHR" && p.stars == 0) {
            match PLANS[i] {
                Plan::Converts(fields, _) => assert_eq!(fields[k].kind, Kind::Deferred, "{name}"),
                _ => assert!(own, "{name}"),
            }
        }
    }
    // And the two whose result is a pointer, `vkGet*ProcAddr`, have the plan.
    assert_eq!((n, PLANS.iter().filter(|p| **p == Plan::Passes).count()), (351, 353));
}

fn extension_of(c: &Command) -> Vec<&'static str> {
    match c.origin {
        Origin::Core(_) => Vec::new(),
        Origin::Extensions(list) => list.iter().map(|&i| EXTENSIONS[usize::from(i)].name).collect(),
    }
}

#[test]
fn commands_have_a_plan() {
    assert_eq!(PLANS.len(), COMMANDS.len());
    let plan = |n: &str| PLANS[usize::from(command_index(n).unwrap())];
    for n in ["vkCmdDraw", "vkCmdBindVertexBuffers", "vkCmdPushConstants", "vkUpdateDescriptorSetWithTemplate"] {
        assert!(passes(command_index(n).unwrap()), "{n}");
    }
    for n in [
        "vkGetDeviceProcAddr",                 // its result is a pointer
        "vkCmdExecuteCommands",                // an array of handles
        "vkCmdPreprocessGeneratedCommandsEXT", // a second handle
        "vkCreateCommandPool",
        "vkSetPrivateData",
        "vkGetPipelineCacheData", // a size_t*
    ] {
        assert!(!passes(command_index(n).unwrap()), "{n}");
    }
    assert!(!passes(u16::MAX));
    for (i, (c, p)) in COMMANDS.iter().zip(PLANS).enumerate() {
        match p {
            Plan::Passes => assert_eq!(passes(i as u16), c.ret != Ret::Ptr, "{}", c.name),
            Plan::Converts(fields, _) => {
                assert_eq!(fields.len(), usize::from(c.params), "{}", c.name);
                for (k, f) in fields.iter().enumerate() {
                    assert_eq!((usize::from(f.at32), f.at32), (8 * k, f.at64), "{}", c.name);
                }
            }
            Plan::Unconverted => assert!(UNCONVERTED.iter().any(|u| u.name == c.name), "{}", c.name),
        }
    }
    assert_eq!(plan("vkCmdDispatchGraphAMDX"), Plan::Unconverted);
}

fn lines(data: &'static str) -> impl Iterator<Item = &'static str> {
    data.lines().filter(|l| !l.starts_with('#'))
}

/// What a 32-bit program cannot use is a list someone read, not whatever the
/// generator left out.
#[test]
fn the_unconverted_are_a_known_list() {
    let now: Vec<String> =
        UNCONVERTED.iter().map(|u| format!("{} {:?} {}", u.name, u.why, u.extensions.join(" "))).collect();
    let known: Vec<&str> = lines(include_str!("data/vulkan-unconverted.txt")).collect();
    for l in &now {
        assert!(known.contains(&l.as_str()), "not in vulkan-unconverted.txt: {l}");
    }
    assert_eq!(now, known);
}

/// Nothing DXVK or Zink may enable needs any of it.
#[test]
fn dxvk_and_zink_use_nothing_unconverted() {
    // Zink's window systems on Linux: a Windows build has win32's.
    const ELSEWHERE: [&str; 2] = ["VK_KHR_wayland_surface", "VK_KHR_xcb_surface"];
    let used: Vec<&str> = lines(include_str!("data/vulkan-used-extensions.txt")).collect();
    assert!(used.len() > 150);
    for l in used {
        let (who, name) = l.split_once(' ').unwrap();
        assert!(extension(name).is_some() || name == "VK_MVK_moltenvk", "{name}: not in the registry");
        if !(who == "zink" && ELSEWHERE.contains(&name)) {
            let bad: Vec<_> = UNCONVERTED.iter().filter(|u| u.extensions.contains(&name)).map(|u| u.name).collect();
            assert!(bad.is_empty(), "{who} uses {name}: {bad:?}");
        }
    }
    assert!(UNCONVERTED.iter().all(|u| !u.extensions.is_empty()), "nothing of the core");
}
