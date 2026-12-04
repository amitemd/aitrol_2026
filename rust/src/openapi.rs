use std::{fs, io, path::Path};

use serde_json::{Map, Value, json};

pub fn load(project_root: &Path, base_path: &str) -> io::Result<Value> {
    let mut files = Vec::new();
    for entry in fs::read_dir(project_root.join("packages/modules"))? {
        let path = entry?.path().join("openapi.json");
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    let root_spec = project_root.join("routes/openapi.json");
    if root_spec.is_file() {
        files.push(root_spec);
    }

    let mut paths = Map::new();
    let mut components = Map::new();
    for file in files {
        let module: Value = serde_json::from_slice(&fs::read(&file)?)
            .map_err(|error| invalid(format!("{}: {error}", file.display())))?;
        let module_paths = object(&module["paths"], "paths")?;
        for (path, operations) in module_paths {
            for (method, operation) in object(operations, path)? {
                let mut operation = operation.clone();
                if matches!(method.as_str(), "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace")
                    && let Some(security) = module.get("security").filter(|value| !value.is_null())
                {
                    let fields = operation.as_object_mut().ok_or_else(|| invalid(format!("{method} {path}")))?;
                    if fields.get("security").is_none_or(Value::is_null) {
                        fields.insert("security".into(), security.clone());
                    }
                }
                merge(&mut paths, path, method, operation)?;
            }
        }
        if let Some(module_components) = module.get("components").filter(|value| !value.is_null()) {
            for (category, definitions) in object(module_components, "components")? {
                for (name, definition) in object(definitions, category)? {
                    merge(&mut components, category, name, definition.clone())?;
                }
            }
        }
    }

    Ok(json!({
        "openapi": "3.1.0",
        "info": {"title": "Aitrol ERP · API de integraciones", "version": "1.0.0"},
        "servers": [{"url": base_path}],
        "paths": paths,
        "components": components,
    }))
}

fn merge(target: &mut Map<String, Value>, group: &str, key: &str, value: Value) -> io::Result<()> {
    let entries = target
        .entry(group)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| invalid(format!("Objeto OpenAPI inválido en {group}")))?;
    if let Some(previous) = entries.get(key).filter(|previous| !previous.is_null())
        && *previous != value
    {
        return Err(invalid(format!("Conflicto OpenAPI en {group}/{key}")));
    }
    entries.insert(key.into(), value);
    Ok(())
}

fn object<'a>(value: &'a Value, field: &str) -> io::Result<&'a Map<String, Value>> {
    value.as_object().ok_or_else(|| invalid(format!("Objeto OpenAPI inválido en {field}")))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_module_contracts_and_inherits_operation_security() {
        let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let document = load(&project_root, "/aitrol").unwrap();

        assert_eq!(document["servers"], json!([{ "url": "/aitrol" }]));
        assert_eq!(
            document["paths"]["/api/v1/activos-fijos/activos"]["get"]["security"],
            json!([{ "BearerToken": [] }])
        );
        assert_eq!(
            document["components"]["securitySchemes"]["BearerToken"]["scheme"],
            "bearer"
        );
    }

    #[test]
    fn rejects_conflicting_definitions_and_keeps_the_original() {
        let mut paths = Map::new();
        let original = json!({ "summary": "Original" });
        merge(&mut paths, "/example", "get", original.clone()).unwrap();
        merge(&mut paths, "/example", "get", original.clone()).unwrap();

        let error = merge(&mut paths, "/example", "get", json!({ "summary": "Otra" })).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(paths["/example"]["get"], original);
    }
}
