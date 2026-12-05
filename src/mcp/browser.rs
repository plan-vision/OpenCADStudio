//! Browser platform for the stdio server's MCP dispatcher. The editor event loop
//! replaces the localhost socket. Snapshot bytes stay private to the editor.
use super::*;
use std::cell::{Cell, RefCell};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

thread_local! {
    static SOURCE_IMAGE: RefCell<Option<(String, Vec<u8>)>> = const {RefCell::new(None)};
    static CAPTURES: RefCell<HashMap<String, Vec<u8>>> = RefCell::default();
    static FILES: RefCell<VecDeque<(String,String)>> = RefCell::default();
}

pub(crate) fn stage_image(name: String, bytes: Vec<u8>) -> String {
    let path = format!("/attachments/{name}");
    SOURCE_IMAGE.with_borrow_mut(|image| *image = Some((path.clone(), bytes)));
    path
}
pub(crate) fn source_image(path: &str) -> Option<Vec<u8>> {
    SOURCE_IMAGE.with_borrow(|image| {
        image
            .as_ref()
            .filter(|(p, _)| p == path)
            .map(|(_, data)| data.clone())
    })
}

const CAPTURE_ROOT: &str = "/.ocs-mcp-captures";
pub(crate) fn is_capture_path(path: &str) -> bool {
    Path::new(path).parent() == Some(Path::new(CAPTURE_ROOT))
}
pub(crate) fn retain_capture(path: &str, bytes: Vec<u8>) {
    CAPTURES.with_borrow_mut(|captures| captures.insert(path.into(), bytes));
}
pub(super) fn private_capture_dir() -> Result<PathBuf, String> {
    Ok(CAPTURE_ROOT.into())
}
pub(super) fn read_private_capture(path: &Path) -> Result<Vec<u8>, String> {
    CAPTURES
        .with_borrow_mut(|c| c.remove(path.to_string_lossy().as_ref()))
        .ok_or_else(|| "No captured image".into())
}
impl Drop for TempCaptureFile {
    fn drop(&mut self) {
        CAPTURES.with_borrow_mut(|c| c.remove(self.0.to_string_lossy().as_ref()));
    }
}
pub(super) fn iso8601_now() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}
async fn delay(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        if let Err(error) = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
        {
            let _ = reject.call1(&JsValue::NULL, &error);
        }
    });
    let _ = JsFuture::from(promise).await;
}

async fn editor(request: &Value, timeout: Duration) -> Result<Value, CallError> {
    let ticket = crate::app::control::ocs_control_submit(request.to_string());
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(reply) = crate::app::control::ocs_control_take(&ticket) {
            return serde_json::from_str(&reply).map_err(CallError::infra);
        }
        if Instant::now() >= deadline {
            return Err(CallError::infra("OpenCAD editor timed out"));
        }
        delay(10).await;
    }
}
pub(super) async fn descriptors() -> Result<Vec<(Descriptor, Value)>, String> {
    let state = editor(&json!({"op":"state"}), Duration::from_secs(10)).await?;
    if state["enabled"] != true || state["ok"] != true {
        return Ok(vec![]);
    }
    let session_id = required_string(&state, "session_id")?.to_owned();
    Ok(vec![(
        Descriptor {
            session_id,
            port: 0,
            token: String::new(),
            pid: None,
        },
        state,
    )])
}
pub(super) async fn sessions(_: bool) -> Result<Vec<Value>, String> {
    Ok(descriptors()
        .await?
        .into_iter()
        .map(|(_, state)| with_bridge_identity(state))
        .collect())
}
pub(super) async fn exchange(
    descriptor: &Descriptor,
    mut request: Value,
    timeout: Duration,
) -> Result<Value, CallError> {
    request["protocol"] = json!(1);
    request["session_id"] = json!(descriptor.session_id);
    let path = request["path"].as_str().map(str::to_owned);
    let save = matches!(request["op"].as_str(), Some("save" | "save_verified"));
    if let Some(path) = &path {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        if request["op"] == "open" {
            let data = FILES
                .with_borrow(|fs| {
                    fs.iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, bytes)| bytes.clone())
                })
                .ok_or("Drawing path unavailable in this browser session")?;
            request["name"] = json!(name);
            request["data_base64"] = json!(data);
            request.as_object_mut().unwrap().remove("path");
        } else if save {
            let exists = FILES.with_borrow(|fs| fs.iter().any(|(p, _)| p == path));
            if request["op"] == "save_verified" && exists && request["overwrite"] != true {
                return Err("File already exists".into());
            }
            request["name"] = json!(name);
            if request["target_format"].is_null() {
                request["target_format"] = json!(name.rsplit('.').next());
            }
        }
    }
    let mut reply = editor(&request, timeout).await?;
    if save && reply["ok"] == true {
        let path = path.or_else(|| reply["result"]["name"].as_str().map(str::to_owned));
        if let (Some(path), Some(data)) = (
            path,
            reply["result"]
                .as_object_mut()
                .and_then(|v| v.remove("data_base64")),
        ) {
            FILES.with_borrow_mut(|fs| {
                fs.retain(|(p, _)| p != &path);
                if fs.len() >= 4 {
                    fs.pop_front();
                }
                fs.push_back((path.clone(), data.as_str().unwrap_or("").into()));
            });
            reply["result"]["path"] = json!(path);
        }
    }
    Ok(reply)
}

#[derive(Default)]
pub(super) struct CancelPump {
    cancelled: std::rc::Rc<RefCell<Option<String>>>,
}
impl CancelPump {
    pub(super) async fn wait_line(&mut self, quantum: Duration, key: Option<&str>) -> PumpEvent {
        if !quantum.is_zero() {
            delay(quantum.as_millis() as i32).await;
        }
        if key.is_some() && self.cancelled.borrow().as_deref() == key {
            self.cancelled.take();
            PumpEvent::Cancelled
        } else {
            PumpEvent::Quiet
        }
    }
}
#[derive(Default)]
struct Connection {
    clients: HashMap<String, GuiClient>,
    tasks: TaskStore,
    resources: ResourceStore,
}

#[wasm_bindgen]
#[derive(Default)]
pub struct BrowserMcpServer {
    connection: Cell<Option<Connection>>,
    cancelled: std::rc::Rc<RefCell<Option<String>>>,
}
#[wasm_bindgen]
impl BrowserMcpServer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            connection: Cell::new(Some(Connection::default())),
            ..Default::default()
        }
    }
    pub fn cancel(&self, id: &str) {
        self.cancelled.replace(Some(id.into()));
    }
    pub async fn dispatch(&self, input: String) -> Result<Option<String>, JsValue> {
        let msg: Value =
            serde_json::from_str(&input).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let mut connection = self
            .connection
            .take()
            .ok_or_else(|| JsValue::from_str("MCP connection busy"))?;
        let mut pump = CancelPump {
            cancelled: self.cancelled.clone(),
        };
        let result = if msg["method"] == "notifications/cancelled" {
            idle_cancel(&mut connection.clients, &msg["params"]).await;
            None
        } else {
            handle_message(
                msg,
                &mut connection.clients,
                &mut connection.tasks,
                &mut connection.resources,
                &mut pump,
            )
            .await
        };
        self.connection.set(Some(connection));
        Ok(result.map(|v| v.to_string()))
    }
}
