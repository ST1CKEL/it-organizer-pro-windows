use crate::wire;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use zeroize::Zeroize;
pub struct Reply {
    pub method: String,
    pub session: String,
    pub epoch: u64,
    pub form_id: Option<u64>,
    pub value: Result<Value, String>,
}
pub struct Bridge {
    tx: Sender<(String, Value, u64, Option<u64>)>,
    pub rx: Receiver<Reply>,
    child: Child,
}
impl Bridge {
    pub fn start(ctx: eframe::egui::Context) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let backend = std::env::var_os("ITOP_BACKEND")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                exe.parent().unwrap().join(if cfg!(windows) {
                    "Organizer.Backend.exe"
                } else {
                    "Organizer.Backend"
                })
            });
        let mut cmd = Command::new(&backend);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if let Some(dir) = std::env::var_os("ITOP_DATA_DIR") {
            cmd.arg("--data-dir").arg(dir);
        }
        let mut child = cmd.spawn().map_err(|e| {
            format!(
                "Backend {} konnte nicht gestartet werden: {e}",
                backend.display()
            )
        })?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, requests) = mpsc::channel::<(String, Value, u64, Option<u64>)>();
        let (replies, rx) = mpsc::channel();
        let map = Arc::new(Mutex::new(HashMap::<u64, (String, u64, String, Option<u64>)>::new()));
        let pending = map.clone();
        let errors = replies.clone();
        let notify = ctx.clone();
        thread::spawn(move || {
            let mut id = 0u64;
            for (method, args, epoch, form_id) in requests {
                id += 1;
                pending.lock().unwrap().insert(
                    id,
                    (
                        method.clone(),
                        epoch,
                        args.get("sessionId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        form_id,
                    ),
                );
                let result = wire::write_frame(
                    &mut input,
                    &json!({"id":id,"method":method,"args":args}),
                    wire::MAX_FRAME_BYTES,
                );
                if let Err(error) = result {
                    pending.lock().unwrap().remove(&id);
                    let too_large = error.kind() == io::ErrorKind::InvalidInput;
                    let _ = errors.send(Reply {
                        method,
                        session: String::new(),
                        epoch,
                        form_id,
                        value: Err(if too_large { "Vorgang enthält zu viele Daten. Inhalt verkleinern und erneut speichern." }
                            else { "Backend-Verbindung wurde beendet." }.into()),
                    });
                    notify.request_repaint();
                    if too_large {
                        continue;
                    }
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = match wire::read_frame(&mut reader, wire::MAX_FRAME_BYTES) {
                    Ok(Some(line)) => line,
                    result => {
                        let text = if result.is_err() {
                            "Backend-Antwort ist ungültig oder zu groß. Bitte App neu starten; gespeicherte Daten bleiben erhalten."
                        } else {
                            "Backend wurde beendet. Bitte App neu starten; gespeicherte Daten bleiben erhalten."
                        };
                        let _ = replies.send(Reply {
                            method: "fatal".into(),
                            session: String::new(),
                            epoch: 0,
                            form_id: None,
                            value: Err(text.into()),
                        });
                        ctx.request_repaint();
                        break;
                    }
                };
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if v["notification"] == "locked" || v["notification"] == "workspace-changed" {
                        let _ = replies.send(Reply {
                            method: v["notification"].as_str().unwrap().into(),
                            session: String::new(),
                            epoch: 0,
                            form_id: None,
                            value: Ok(Value::Null),
                        });
                        line.zeroize();
                        ctx.request_repaint();
                        continue;
                    }
                    let id = v["id"].as_u64().unwrap_or(0);
                    if let Some((method, epoch, session, form_id)) = map.lock().unwrap().remove(&id) {
                        let value = if v["ok"] == true {
                            Ok(v["result"].clone())
                        } else {
                            Err(v["error"]
                                .as_str()
                                .unwrap_or("Unbekannter Backend-Fehler")
                                .into())
                        };
                        let _ = replies.send(Reply {
                            method,
                            session,
                            epoch,
                            form_id,
                            value,
                        });
                        ctx.request_repaint();
                    }
                } else {
                    line.zeroize();
                    let _=replies.send(Reply{method:"fatal".into(),session:String::new(),epoch:0,form_id:None,value:Err("Backend-Antwort ist ungültig. Bitte App neu starten; gespeicherte Daten bleiben erhalten.".into())});
                    ctx.request_repaint();
                    break;
                }
                line.zeroize();
            }
        });
        Ok(Self { tx, rx, child })
    }
    pub fn call(&self, method: &str, args: Value, epoch: u64, form_id: Option<u64>) {
        let _ = self.tx.send((method.into(), args, epoch, form_id));
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        // Closing the request channel closes stdin: the backend revokes grants on EOF.
        let (replacement, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.tx, replacement));
        for _ in 0..20 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
