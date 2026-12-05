//! Read-only inspection of a conversion, including a fresh decode of its outbound bytes.
use super::*;
use std::collections::BTreeMap;

fn inventory(doc: &document::Document) -> Value {
    let mut groups = BTreeMap::<(String, String), Vec<Value>>::new();
    for entity in doc.model_space_entities() {
        let c = entity.common();
        let kind = crate::entities::traits::entity_type_name(entity);
        let mut shape = Vec::new();
        // Quantize at a micrometre in a drawing authored in millimetres.
        let q = |v: f64| (v * 1000.0).round() as i64;
        if let Some((_, text, pos)) = super::text_ops::entity_text_info(entity, doc) {
            shape.push(json!([text, pos.map(q)]));
            if let document::EntityType::Text(t) = entity {
                use document::entities::TextHorizontalAlignment::{Aligned, Fit};
                shape.push(json!([
                    format!("{:?}", t.horizontal_alignment),
                    format!("{:?}", t.vertical_alignment),
                    q(t.height),
                    q(t.rotation.sin()),
                    q(t.rotation.cos())
                ]));
                if matches!(t.horizontal_alignment, Aligned | Fit) {
                    shape.push(json!(t.alignment_point.map(|p| [q(p.x), q(p.y), q(p.z)])));
                }
            }
        } else if let document::EntityType::LwPolyline(p) = entity {
            shape.push(json!(p.is_closed));
            for v in &p.vertices {
                shape.push(json!([
                    q(v.location.x),
                    q(v.location.y),
                    (v.bulge * 1e8).round() as i64
                ]));
            }
        } else {
            let (lo, hi) = crate::entities::bounds::entity_bounds(entity);
            shape.push(json!([lo.map(q), hi.map(q)]));
        }
        for r in c
            .extended_data
            .records()
            .iter()
            .filter(|r| r.application_name == "VISIONR_ROOM")
        {
            shape.push(json!(format!("{:?}", r.values)));
        }
        groups
            .entry((c.layer.clone(), kind.into()))
            .or_default()
            .push(json!(shape));
    }
    let mut layers: Vec<_> = doc.layers.iter().map(|l| l.name.clone()).collect();
    layers.sort();
    let groups: Vec<_> = groups
        .into_iter()
        .map(|((l, k), items)| {
            let mut keys: Vec<_> = items.into_iter().map(|v| v.to_string()).collect();
            keys.sort();
            json!([l, k, keys])
        })
        .collect();
    json!({"units":doc.header.insertion_units,"layers":layers,"geometry":groups})
}

impl OpenCADStudio {
    pub(super) fn conversion_audit(&self, req: &Value) -> Result<Value, Value> {
        let doc = &self.tabs[self.active_tab].scene.document;
        if req.get("data_base64").is_some() {
            let (name, bytes) = open_bytes_request(req)?;
            let reopened =
                crate::io::load_bytes(&name, bytes).map_err(|e| failure("roundtrip_read", e))?;
            let a = inventory(doc);
            let b = inventory(&reopened);
            if a != b {
                let reason = if a["units"] != b["units"] {
                    "drawing units".to_owned()
                } else if a["layers"] != b["layers"] {
                    "layer names".to_owned()
                } else {
                    let before = a["geometry"].as_array().unwrap();
                    let after = b["geometry"].as_array().unwrap();
                    let group = before
                        .iter()
                        .find(|g| !after.contains(g))
                        .or_else(|| after.iter().find(|g| !before.contains(g)));
                    group.map_or_else(
                        || "model geometry".to_owned(),
                        |g| format!("{} geometry or metadata on layer {}", g[1], g[0]),
                    )
                };
                return Err(failure(
                    "roundtrip_mismatch",
                    format!("Reopened drawing differs in {reason}"),
                ));
            }
            return Ok(
                json!({"reopened":true,"units":b["units"],"layers":b["layers"],"entities":reopened.model_space_entities().count()}),
            );
        }
        let selected = req["layer"].as_str();
        let mut closed = BTreeMap::<String, usize>::new();
        let mut outlines = Vec::new();
        let mut labels = Vec::new();
        let mut label_layers = BTreeMap::<String, usize>::new();
        let mut vertices = 0usize;
        for entity in doc.model_space_entities() {
            if let document::EntityType::LwPolyline(p) = entity {
                if p.is_closed {
                    *closed.entry(p.common.layer.clone()).or_default() += 1;
                    if Some(p.common.layer.as_str()) == selected {
                        vertices += p.vertices.len();
                        if vertices > 100000 {
                            return Err(failure(
                                "audit_limit",
                                "Too many outline vertices on this layer",
                            ));
                        }
                        outlines.push(json!({"handle":format!("{:X}",p.common.handle.value()),"vertices":p.vertices.iter().map(|v|[v.location.x,v.location.y,v.bulge]).collect::<Vec<_>>()}));
                    }
                }
            }
            if let Some((_, text, pos)) = super::text_ops::entity_text_info(entity, doc) {
                let layer = &entity.common().layer;
                *label_layers.entry(layer.clone()).or_default() += 1;
                if selected.is_some() {
                    if labels.len() >= 20000 {
                        return Err(failure("audit_limit", "Too many labels"));
                    }
                    labels.push(json!({"text":text,"layer":layer,"x":pos[0],"y":pos[1]}));
                }
            }
        }
        Ok(
            json!({"labelLayers":label_layers,"closedByLayer":closed,"outlines":outlines,"labels":labels,"units":doc.header.insertion_units}),
        )
    }
}
