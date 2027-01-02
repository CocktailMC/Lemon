//! Edges point from an enabled client mod to its required providers.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct Mod {
    pub ids: Vec<String>,
    requires: BTreeMap<String, String>,
}

impl Mod {
    // Fabric API bundles its modules as JARs. Read only declared entries,
    // with a shared decompression limit and no recursive archive traversal.
    pub fn read(doc: &Value, path: &Path) -> Self {
        let mut m = Self::parse(doc);
        if doc["environment"] == "server" {
            m.requires.clear();
        }
        if let Some(jars) = doc["jars"].as_array()
            && let Ok(file) = File::open(path)
            && let Ok(mut zip) = ZipArchive::new(file)
        {
            let mut left = 32u64 << 20;
            for jar in jars.iter().take(256) {
                let Some(name) = jar["file"].as_str() else {
                    continue;
                };
                let Ok(entry) = zip.by_name(name) else {
                    continue;
                };
                if entry.size() > left || entry.size() > 8 << 20 {
                    continue;
                }
                let mut bytes = vec![];
                let size = entry.size();
                left -= size;
                if entry.take(size + 1).read_to_end(&mut bytes).is_ok()
                    && bytes.len() as u64 == size
                    && let Ok(mut nested) = ZipArchive::new(std::io::Cursor::new(bytes))
                    && let Ok(file) = nested.by_name("fabric.mod.json")
                    && let Ok(v) = serde_json::from_reader::<_, Value>(file.take(131073))
                {
                    m.ids.extend(Self::parse(&v).ids);
                }
            }
        }
        m
    }

    fn parse(doc: &Value) -> Self {
        let mut m = Self::default();
        let quilt = &doc["quilt_loader"];
        let info = if quilt.is_object() { quilt } else { doc };
        if let Some(id) = info["id"].as_str() {
            m.ids.push(plain(id))
        }
        for alias in info["provides"].as_array().into_iter().flatten() {
            if let Some(id) = alias.as_str().or_else(|| alias["id"].as_str()) {
                m.ids.push(plain(id))
            }
        }
        let mut require = |id: &str, version: &Value| {
            if !matches!(
                id,
                "minecraft"
                    | "java"
                    | "fabricloader"
                    | "quilt_loader"
                    | "forge"
                    | "neoforge"
                    | "fabric-loader"
            ) {
                let range = version.as_str().map(plain).unwrap_or_else(|| {
                    if version.is_array() {
                        plain(&version.to_string())
                    } else {
                        String::new()
                    }
                });
                m.requires.insert(plain(id), range);
            }
        };
        if let Some(deps) = info["depends"].as_object() {
            for (id, v) in deps {
                require(id, v)
            }
        }
        for dep in info["depends"].as_array().into_iter().flatten() {
            if dep["optional"] != true
                && dep["unless"].is_null()
                && let Some(id) = dep.as_str().or_else(|| dep["id"].as_str())
            {
                require(id, &dep["versions"]);
            }
        }
        for item in doc["mods"].as_array().into_iter().flatten() {
            if let Some(id) = item["modId"].as_str() {
                if !m.ids.iter().any(|s| s == id) {
                    m.ids.push(plain(id))
                }
                for d in doc["dependencies"][id].as_array().into_iter().flatten() {
                    if d["side"] != "SERVER"
                        && (d["type"] == "required"
                            || (d["type"].is_null() && d["mandatory"] != false))
                        && let Some(id) = d["modId"].as_str()
                    {
                        require(id, &d["versionRange"])
                    }
                }
            }
        }
        m
    }
}

#[derive(Debug)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub range: String,
    pub status: &'static str,
}
#[derive(Default)]
pub struct Graph {
    pub edges: Vec<Edge>,
    pub missing: BTreeSet<String>,
    pub unknown: usize,
    pub disabled: BTreeSet<String>,
}
impl Graph {
    pub fn build(items: &[Item]) -> Self {
        let mut graph = Self::default();
        let mut providers = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        for (i, item) in items.iter().enumerate() {
            if item.enabled && item.module.ids.is_empty() {
                graph.unknown += 1
            }
            for id in &item.module.ids {
                if item.enabled {
                    if let Some(old) = providers.insert(id, i)
                        && old != i
                    {
                        graph.edges.push(Edge {
                            from: item.file.clone(),
                            to: id.clone(),
                            range: String::new(),
                            status: "重复提供",
                        });
                    }
                } else {
                    disabled.insert(id);
                }
            }
        }
        // Explicit stack keeps malformed chains and cycles off the call stack.
        let mut state = vec![0; items.len()];
        for (i, item) in items.iter().enumerate() {
            if !item.enabled || state[i] != 0 || item.module.ids.is_empty() {
                continue;
            }
            let mut stack = vec![(i, false)];
            while let Some((j, exit)) = stack.pop() {
                let m = &items[j].module;
                if exit {
                    for (to, range) in &m.requires {
                        let status = match providers.get(to) {
                            Some(&k) if k == j => continue,
                            Some(&k) if state[k] == 1 => "循环",
                            Some(_) => "已安装",
                            None if disabled.contains(to) => {
                                graph.disabled.insert(to.clone());
                                "已停用"
                            }
                            None => {
                                graph.missing.insert(to.clone());
                                "缺失"
                            }
                        };
                        graph.edges.push(Edge {
                            from: m.ids[0].clone(),
                            to: to.clone(),
                            range: range.clone(),
                            status,
                        });
                    }
                    state[j] = 2;
                } else if state[j] == 0 {
                    state[j] = 1;
                    stack.push((j, true));
                    for id in m.requires.keys().rev() {
                        if let Some(&k) = providers.get(id)
                            && state[k] == 0
                        {
                            stack.push((k, false))
                        }
                    }
                }
            }
        }
        graph
    }
}
