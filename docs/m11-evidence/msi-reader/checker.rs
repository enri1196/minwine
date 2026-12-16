use std::fs;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let exe = fs::read(&args[1]).unwrap();
    let out = std::path::Path::new(&args[2]);
    let containers = redist::burn::containers(&exe).unwrap();
    for (ci, c) in containers.iter().enumerate() {
        let cab = redist::cab::Cabinet::parse(c).unwrap();
        let all = cab.extract(|_| true).unwrap();
        for (name, bytes) in all {
            let opened = msi_package::Package::open(bytes.clone()); eprintln!("container {ci} entry {name} {} bytes: {}", bytes.len(), match &opened { Ok(_) => "package".to_string(), Err(e) => e.to_string() }); let Ok(mut p) = opened else { continue };
            let props = p.properties().unwrap();
            let pname = props.get("ProductName").cloned().unwrap_or_default(); eprintln!("  ProductName {pname}");
            if !pname.contains("X64") { continue }
            let tag = format!("c{ci}-{name}");
            fs::write(out.join(format!("{tag}.msi")), &bytes).unwrap();
            println!("== package {tag}.msi: {:?}", p.package_type());
            println!("flags {:?}", p.flags());
            for k in ["ProductName", "ProductVersion", "ProductCode", "UpgradeCode", "Manufacturer"] {
                println!("Property {k} = {}", props.get(k).map(String::as_str).unwrap_or("(none)"));
            }
            let mut tables = p.table_names(); tables.sort();
            println!("tables ({}): {}", tables.len(), tables.join(" "));
            let media = p.table("Media").unwrap().unwrap();
            for r in &media.rows { println!("Media {}", r.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" | ")); }
            for t in ["Component", "Registry"] {
                let tab = p.table(t).unwrap().unwrap();
                println!("table {t}: columns {}", tab.columns.join(" "));
                for r in &tab.rows {
                    let line = r.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" | ");
                    if t == "Component" && !line.contains("Runtime_Detection") { continue }
                    if t == "Registry" && !line.contains("Runtimes") { continue }
                    println!("{t} {line}");
                }
            }
            let dirs = p.directories(&|_| None).unwrap();
            for (k, d) in &dirs { println!("Directory {k}: target {} source {}", d.target.join("\\"), d.source.join("\\")); }
            let files = p.files(&dirs).unwrap();
            println!("files: {}", files.len());
            for f in &files { println!("File {} size {} seq {} attr {:#x} disk {} source {:?} target {}", f.key, f.size, f.sequence, f.attributes, f.disk, f.source, f.target.join("\\")); }
            let embedded: Vec<_> = files.iter().filter(|f| matches!(f.source, msi_package::Source::Embedded{..})).cloned().collect();
            let got = p.extract(&embedded).unwrap();
            // External cabinets: the bundle's other cabinet payloads, matched by key.
            let mut ext_found = 0usize;
            for f in files.iter().filter(|f| matches!(f.source, msi_package::Source::External{..})) {
                let mut hit = None;
                for c in containers.iter() { let cab = redist::cab::Cabinet::parse(c).unwrap();
                    for (_, payload) in cab.extract(|_| true).unwrap() {
                        let Ok(inner) = redist::cab::Cabinet::parse(&payload) else { continue };
                        if let Some(e) = inner.files().iter().find(|e| e.name == f.key) {
                            assert_eq!(e.size, f.size, "size of {}", f.key);
                            let b = inner.extract(|x| x.name == f.key).unwrap().remove(0).1;
                            hit = Some(b);
                        }
                    }
                }
                let b = hit.unwrap_or_else(|| panic!("no external cabinet holds {}", f.key));
                let dir = out.join(&tag); fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join(&f.name.long), b).unwrap();
                ext_found += 1;
            }
            println!("external-cabinet files found by key with matching FileSize: {ext_found}");
            let dir = out.join(&tag); fs::create_dir_all(&dir).unwrap();
            for (f, (_, b)) in embedded.iter().zip(&got) { fs::write(dir.join(&f.name.long), b).unwrap(); }
            println!("extracted {} of {} files from embedded cabinets", got.len(), files.len());
        }
    }
}
