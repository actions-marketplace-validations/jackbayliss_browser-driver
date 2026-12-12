//! Chrome in another container, or on another machine. `serve` starts one for whoever asks, with the
//! flags they ask for, and `Remote` is the asking side. Every client gets a Chrome of its own, as it
//! would locally, which closes when they go.
//!
//! The browser's traffic comes back through the client, so it sees the network the tests do: a server
//! the test started on 127.0.0.1, and every host name the tests' machine knows.
//!
//! Each connection starts with one line of JSON, which says what it's for:
//!
//! - `{"args": [...]}` starts Chrome. It's answered with `{"url": "ws://...", "session": "..."}`, and the
//!   connection is Chrome's DevTools websocket from then on.
//! - `{"tunnel": session}` is sent a line for each connection that Chrome wants to make:
//!   `{"id": 1, "host": "localhost", "port": 8000}`.
//! - `{"connected": id}` is that connection, made by the client. `{"refused": id}` says it couldn't be.
//! - `{"upload": name, "session": session, "size": bytes}`, then the bytes, saves a file where Chrome can
//!   read it. It's answered with `{"path": "..."}`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, anyhow, bail};
use futures_util::future::select_ok;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream, ToSocketAddrs, lookup_host};
use tokio::sync::{mpsc, oneshot};

use crate::browser::Chrome;

/// A Chrome that was started for us somewhere else.
#[derive(Clone, Debug)]
pub(crate) struct Remote {
    address: String,
    session: String,
}

impl Remote {
    /// Starts a Chrome there, and returns the connection to it with its DevTools URL.
    pub async fn launch(address: &str, args: &[String]) -> Result<(Self, TcpStream, String)> {
        let address = address.trim_start_matches("tcp://").trim_start_matches("http://").trim_end_matches('/').to_owned();

        let mut stream = connect(&address).await?;
        let reply = ask(&mut stream, &json!({ "args": args }), &[]).await?;
        let url = reply["url"].as_str().context("no DevTools URL")?.to_owned();
        let session = reply["session"].as_str().context("no session")?.to_owned();

        let mut tunnel = connect(&address).await?;
        tell(&mut tunnel, &json!({ "tunnel": session })).await?;
        tokio::spawn(carry(tunnel, address.clone()));

        Ok((Self { address, session }, stream, url))
    }

    /// Copies a file to where Chrome can read it, and returns its path there.
    pub async fn upload(&self, path: &str) -> Result<String> {
        let name = Path::new(path).file_name().and_then(|name| name.to_str()).with_context(|| format!("{path} is not a file"))?;
        let contents = std::fs::read(path).with_context(|| format!("could not read {path}"))?;

        let mut stream = connect(&self.address).await?;
        let reply = ask(&mut stream, &json!({ "upload": name, "session": self.session, "size": contents.len() }), &contents).await?;

        Ok(reply["path"].as_str().context("no path")?.to_owned())
    }
}

async fn connect(address: &str) -> Result<TcpStream> {
    let stream = dial(address).await.with_context(|| {
        format!("could not reach the browser at {address}, which is where BROWSER_DRIVER_URL says it is. Is its container running?")
    })?;
    stream.set_nodelay(true)?;

    Ok(stream)
}

/// Connects to every address of the host at once, and takes the first that answers. One by one,
/// Windows spends two seconds finding that nothing listens on localhost's IPv6 address.
async fn dial(address: impl ToSocketAddrs) -> Result<TcpStream> {
    let addresses: Vec<_> = lookup_host(address).await?.map(|address| Box::pin(TcpStream::connect(address))).collect();

    if addresses.is_empty() {
        bail!("the host has no address");
    }

    Ok(select_ok(addresses).await?.0)
}

async fn tell(stream: &mut TcpStream, message: &Value) -> Result<()> {
    Ok(stream.write_all(format!("{message}\n").as_bytes()).await?)
}

/// Sends the request, and what comes with it, and reads the one line of reply.
async fn ask(stream: &mut TcpStream, request: &Value, contents: &[u8]) -> Result<Value> {
    tell(stream, request).await?;
    stream.write_all(contents).await?;

    // Nothing follows the reply until Chrome is spoken to, so the buffer never holds more than it.
    let mut line = String::new();
    BufReader::new(&mut *stream).read_line(&mut line).await?;

    let reply: Value = serde_json::from_str(&line).context("the browser's container closed the connection")?;

    match reply["error"].as_str() {
        Some(error) => Err(anyhow!("{error}")),
        None => Ok(reply),
    }
}

/// Makes the connections that Chrome asks for, from here, until it's gone.
async fn carry(tunnel: TcpStream, address: String) {
    let mut lines = BufReader::new(tunnel).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        let address = address.clone();

        tokio::spawn(async move {
            let wanted: Value = serde_json::from_str(&line)?;
            let host = wanted["host"].as_str().context("no host")?;
            let port = wanted["port"].as_u64().context("no port")? as u16;

            let target = dial((host, port)).await;
            let mut back = connect(&address).await?;

            match target {
                Ok(mut target) => {
                    target.set_nodelay(true)?;
                    tell(&mut back, &json!({ "connected": wanted["id"] })).await?;
                    copy_bidirectional(&mut back, &mut target).await?;
                }
                Err(_) => tell(&mut back, &json!({ "refused": wanted["id"] })).await?,
            }

            anyhow::Ok(())
        });
    }
}

/// What the connections of `serve` need to find each other by.
#[derive(Default)]
struct Server {
    /// The connections each Chrome wants, for its client's tunnel to pick up.
    wanted: Mutex<HashMap<String, mpsc::UnboundedReceiver<Value>>>,
    /// Chrome's side of those connections, until the client answers.
    waiting: Mutex<HashMap<u64, oneshot::Sender<TcpStream>>>,
    next_id: AtomicU64,
}

/// Starts a Chrome for each client that asks, until stopped.
pub async fn serve(listener: TcpListener, executable: PathBuf) -> Result<()> {
    let server = Arc::<Server>::default();

    loop {
        let (stream, _) = listener.accept().await?;
        stream.set_nodelay(true)?;

        let (server, executable) = (Arc::clone(&server), executable.clone());

        tokio::spawn(async move {
            if let Err(error) = server.answer(stream, &executable).await {
                eprintln!("{error:#}");
            }
        });
    }
}

impl Server {
    async fn answer(self: Arc<Self>, stream: TcpStream, executable: &Path) -> Result<()> {
        let mut stream = BufReader::new(stream);
        let mut line = String::new();

        // A health check connects and leaves without a word.
        if stream.read_line(&mut line).await? == 0 {
            return Ok(());
        }

        let request: Value = serde_json::from_str(&line).context("a client that isn't a browser driver connected")?;

        if let Some(id) = request["connected"].as_u64() {
            let chrome = self.waiting.lock().unwrap().remove(&id);

            if let Some(chrome) = chrome {
                let _ = chrome.send(stream.into_inner());
            }
        } else if let Some(id) = request["refused"].as_u64() {
            self.waiting.lock().unwrap().remove(&id);
        } else if let Some(session) = request["tunnel"].as_str() {
            let wanted = self.wanted.lock().unwrap().remove(session);
            let mut wanted = wanted.context("no such session")?;

            while let Some(connection) = wanted.recv().await {
                stream.write_all(format!("{connection}\n").as_bytes()).await?;
            }
        } else if request.get("upload").is_some() {
            let reply = match save(&mut stream, &request).await {
                Ok(path) => json!({ "path": path }),
                Err(error) => json!({ "error": format!("{error:#}") }),
            };

            stream.write_all(format!("{reply}\n").as_bytes()).await?;
        } else {
            self.host(stream, &request, executable).await?;
        }

        Ok(())
    }

    /// Runs a Chrome for the client until either of them goes.
    async fn host(self: Arc<Self>, mut stream: BufReader<TcpStream>, request: &Value, executable: &Path) -> Result<()> {
        let proxy = TcpListener::bind("127.0.0.1:0").await?;

        // Before the client's flags, so that one with a proxy of its own wins. Chrome never sends
        // localhost to a proxy unless told to.
        let mut args = vec![format!("--proxy-server=socks5://{}", proxy.local_addr()?), "--proxy-bypass-list=<-loopback>".to_owned()];
        args.extend(serde_json::from_value::<Vec<String>>(request["args"].clone())?);

        let started = async {
            let chrome = Chrome::start(executable, &args).await?;
            let devtools = TcpStream::connect(chrome.address()?).await?;
            devtools.set_nodelay(true)?;

            anyhow::Ok((chrome, devtools))
        };

        let (mut chrome, devtools) = match started.await {
            Ok(started) => started,
            Err(error) => {
                stream.write_all(format!("{}\n", json!({ "error": format!("{error:#}") })).as_bytes()).await?;
                return Ok(());
            }
        };

        let session = chrome.profile.file_name().and_then(|name| name.to_str()).context("no session")?.to_owned();
        let (wants, wanted) = mpsc::unbounded_channel();
        self.wanted.lock().unwrap().insert(session.clone(), wanted);
        let proxying = tokio::spawn(Arc::clone(&self).proxy(proxy, wants));

        let reply = json!({ "url": chrome.url, "session": session });

        if stream.write_all(format!("{reply}\n").as_bytes()).await.is_ok() {
            let (mut from_client, mut to_client) = stream.into_inner().into_split();
            let (mut from_chrome, mut to_chrome) = devtools.into_split();

            tokio::select! {
                _ = tokio::io::copy(&mut from_client, &mut to_chrome) => {}
                _ = tokio::io::copy(&mut from_chrome, &mut to_client) => {}
            }
        }

        chrome.kill().await;
        proxying.abort();
        self.wanted.lock().unwrap().remove(&session);

        Ok(())
    }

    /// The SOCKS proxy that one Chrome connects through.
    async fn proxy(self: Arc<Self>, listener: TcpListener, wants: mpsc::UnboundedSender<Value>) {
        while let Ok((chrome, _)) = listener.accept().await {
            tokio::spawn(Arc::clone(&self).relay(chrome, wants.clone()));
        }
    }

    async fn relay(self: Arc<Self>, mut chrome: TcpStream, wants: mpsc::UnboundedSender<Value>) -> Result<()> {
        chrome.set_nodelay(true)?;

        let (host, port) = socks_request(&mut chrome).await?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, client) = oneshot::channel();

        self.waiting.lock().unwrap().insert(id, sender);
        wants.send(json!({ "id": id, "host": host, "port": port }))?;

        // Refusing drops the sender.
        let Ok(mut client) = client.await else {
            return Ok(chrome.write_all(&socks_reply(0x05)).await?);
        };

        chrome.write_all(&socks_reply(0x00)).await?;
        copy_bidirectional(&mut chrome, &mut client).await?;

        Ok(())
    }
}

/// Reads where Chrome wants to connect to, as SOCKS 5 (RFC 1928) asks it.
async fn socks_request(stream: &mut TcpStream) -> Result<(String, u16)> {
    let [_, methods] = read::<2>(stream).await?;
    stream.read_exact(&mut vec![0; methods.into()]).await?;
    stream.write_all(&[0x05, 0x00]).await?;

    let [_, command, _, kind] = read::<4>(stream).await?;

    if command != 0x01 {
        bail!("only connections can be proxied");
    }

    let host = match kind {
        0x01 => std::net::Ipv4Addr::from(read::<4>(stream).await?).to_string(),
        0x04 => std::net::Ipv6Addr::from(read::<16>(stream).await?).to_string(),
        _ => {
            let [length] = read::<1>(stream).await?;
            let mut name = vec![0; length.into()];
            stream.read_exact(&mut name).await?;

            String::from_utf8(name)?
        }
    };

    Ok((host, u16::from_be_bytes(read::<2>(stream).await?)))
}

fn socks_reply(status: u8) -> [u8; 10] {
    [0x05, status, 0x00, 0x01, 0, 0, 0, 0, 0, 0]
}

async fn read<const N: usize>(stream: &mut TcpStream) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    stream.read_exact(&mut bytes).await?;

    Ok(bytes)
}

/// Saves an upload in the profile of the Chrome it's for, so it's removed with it.
async fn save(stream: &mut BufReader<TcpStream>, request: &Value) -> Result<PathBuf> {
    static UPLOADS: AtomicU64 = AtomicU64::new(0);

    let file_name = |key: &str| request[key].as_str().and_then(|name| Path::new(name).file_name()).with_context(|| format!("no {key}"));
    let (name, session) = (file_name("upload")?, std::env::temp_dir().join(file_name("session")?));

    let mut contents = Vec::new();
    stream.take(request["size"].as_u64().context("no size")?).read_to_end(&mut contents).await?;

    if !session.is_dir() {
        bail!("no such session");
    }

    // Files with the same name, from different folders, can be chosen together.
    let folder = session.join(format!("upload-{}", UPLOADS.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&folder)?;

    let path = folder.join(name);
    std::fs::write(&path, contents)?;

    Ok(path)
}
