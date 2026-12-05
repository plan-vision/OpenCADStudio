//! Inspect and import a page supplied by the embedding host. The registered
//! source belongs to this editor instance and dies when its frame closes.
use super::*;
use crate::scene::model::{pdf_raster, pdf_vector};
use base64::Engine as _;
use std::sync::Arc;

const HOST_PDF: &str = "embedded-source.pdf";

impl OpenCADStudio {
    pub(super) fn control_pdf_page(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let invalid = |msg| failure("invalid_pdf", msg);
        let action = string(req, "action")?;
        if action == "load" {
            if crate::media::pdf_source::registered_source_bytes(HOST_PDF).is_some() {
                return Err(invalid("A PDF is already open in this editor"));
            }
            let data = string(req, "data_base64")?;
            if data.len() > (32 << 20) {
                return Err(invalid("PDF exceeds the input limit"));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| invalid("Invalid PDF bytes"))?;
            pdf_raster::register_source(HOST_PDF, Arc::new(bytes));
            let count = pdf_raster::page_count(HOST_PDF)
                .ok_or_else(|| invalid("Unreadable or encrypted PDF"))?;
            self.set_control_result(json!({"pages":count}));
            return Ok(Task::none());
        }
        if crate::media::pdf_source::registered_source_bytes(HOST_PDF).is_none() {
            return Err(invalid("Load a PDF first"));
        }
        let page = req["page"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(|| invalid("Choose a page"))?
            .to_string();
        let (width, height) = pdf_raster::page_size_inches(HOST_PDF, &page)
            .ok_or_else(|| invalid("Page unavailable"))?;
        match action {
            "inspect" => {
                let content = pdf_vector::page_content(HOST_PDF, &page)
                    .ok_or_else(|| invalid("Cannot inspect PDF content"))?;
                let image_area: f64 = content
                    .images
                    .iter()
                    .map(|img| {
                        (img.u[0] * img.v[1] - img.u[1] * img.v[0]).abs()
                            * f64::from(img.width)
                            * f64::from(img.height)
                    })
                    .sum();
                self.set_control_result(json!({"paths":content.paths.len(),"texts":content.texts.len(),"images":content.images.len(),
                    "unitsPerInch":pdf_raster::page_units_per_inch(HOST_PDF,&page).unwrap_or(1.0),"imageAreaFraction":(image_area/(width*height)).min(1.0),"widthInches":width,"heightInches":height}));
            }
            "survey" => {
                let content = pdf_vector::page_content(HOST_PDF,&page)
                    .ok_or_else(||invalid("Cannot inspect PDF vectors"))?;
                let region: [f64;4] = serde_json::from_value(req.get("crop").cloned().unwrap_or(json!([0,0,1,1])))
                    .map_err(|_|invalid("Expected four normalized crop coordinates"))?;
                let normalized = |p:[f64;2]| [p[0]/width,1.0-p[1]/height];
                let inside = |p:[f64;2]| region[0]<=p[0] && p[0]<=region[2] && region[1]<=p[1] && p[1]<=region[3];
                let mut lines=Vec::new();
                for path in &content.paths {
                    for sub in &path.subpaths {
                        for segment in &sub.segments {
                            if let pdf_vector::Segment::Line(a,b)=segment {
                                let (start,end)=(normalized(*a),normalized(*b));
                                if inside(start) || inside(end) || inside([(start[0]+end[0])/2.0,(start[1]+end[1])/2.0]) {
                                    lines.push(((a[0]-b[0]).hypot(a[1]-b[1]),start,end));
                                }
                            }
                        }
                    }
                }
                lines.sort_by(|a,b|b.0.total_cmp(&a.0));
                let texts:Vec<_>=content.texts.iter().filter(|t|inside(normalized(t.origin))).collect();
                self.set_control_result(json!({"segmentsFound":lines.len(),"longest":lines.iter().take(40).map(|(len,a,b)|json!({"pageInches":len,"start":a,"end":b})).collect::<Vec<_>>(),
                    "textsFound":texts.len(),"texts":texts.iter().take(120).map(|t|json!({"text":t.text,"point":normalized(t.origin)})).collect::<Vec<_>>()}));
            }
            "preview" => {
                let dpi = (2048.0 / width.max(height)).min(300.0) as f32;
                let image = pdf_raster::rasterize_page_at_dpi(HOST_PDF, &page, dpi)
                    .ok_or_else(|| invalid("Cannot render PDF page"))?;
                let mut png = Vec::new();
                use image::ImageEncoder as _;
                image::codecs::png::PngEncoder::new(&mut png)
                    .write_image(
                        &image.pixels,
                        image.width,
                        image.height,
                        image::ExtendedColorType::Rgba8,
                    )
                    .map_err(|_| invalid("Cannot encode page"))?;
                self.set_control_result(
                    json!({"png":base64::engine::general_purpose::STANDARD.encode(png)}),
                );
            }
            "import" => {
                if self.read_only {
                    return Err(failure("read_only", "Drawing is read-only"));
                }
                let scale = req["scale"]
                    .as_f64()
                    .filter(|s| s.is_finite() && *s > 0.0)
                    .ok_or_else(|| invalid("Positive scale required"))?;
                let import = crate::modules::insert::pdf_import::PdfFileImport {
                    path: HOST_PDF.into(),
                    page,
                    scale,
                    rotation: 0.0,
                    insertion: glam::DVec3::ZERO,
                };
                return Ok(self.import_host_pdf(self.active_tab, import));
            }
            _ => return Err(invalid("Unknown PDF page action")),
        }
        Ok(Task::none())
    }
}
