//! One TLS connection to `tnomd` on tokio, with the frames and the
//! operations of `im-wire`, for the driver of run 2. It has no MLS and
//! no vault: it only makes logs and moves records.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, ensure, Context, Result};
use im_token::{BlindState, KeyId, PublicKey};
use im_wire::{
    AccessToken, Blinded, Fixed, Hash, LogId, Operation, Outcome, Reply,
    Request, Response, Token, TokenKind, MAX_FRAME, PROTOCOL_VERSION,
};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::TlsConnector;

/// The time for the TCP connect and the TLS handshake.
pub const CONNECT_LIMIT: Duration = Duration::from_secs(20);
/// The time for one request that is not a `watch`.
pub const REQUEST_LIMIT: Duration = Duration::from_secs(30);

/// The TLS settings of `tnom` (TLS 1.3 and the pin), for tokio.
pub fn connector(pin: &Token) -> Result<TlsConnector> {
    let config = im_net::client_config(pin.clone())?;
    Ok(TlsConnector::from(Arc::new(config)))
}

pub struct Conn {
    stream: TlsStream<TcpStream>,
    next: u64,
}

impl Conn {
    pub async fn open(
        address: SocketAddr,
        tls: &TlsConnector,
    ) -> Result<Conn> {
        let connect = async {
            let socket = TcpStream::connect(address).await?;
            socket.set_nodelay(true)?;
            let name = ServerName::IpAddress(address.ip().into());
            let stream = tls.connect(name, socket).await?;
            Ok::<_, std::io::Error>(stream)
        };
        let stream = tokio::time::timeout(CONNECT_LIMIT, connect)
            .await
            .map_err(|_| anyhow!("connect: no answer"))??;
        Ok(Conn { stream, next: 1 })
    }

    /// Sends one request and reads its response in `limit`. An error is
    /// a lost connection: the caller opens a new one.
    pub async fn call(
        &mut self,
        operation: Operation,
        limit: Duration,
    ) -> Result<Outcome> {
        let request_id = self.next;
        self.next += 1;
        let request =
            Request { version: PROTOCOL_VERSION, request_id, operation };
        let bytes = serde_json::to_vec(&request)?;
        ensure!((1..=MAX_FRAME).contains(&bytes.len()), "frame too large");
        let exchange = async {
            self.stream
                .write_all(&(bytes.len() as u32).to_be_bytes())
                .await?;
            self.stream.write_all(&bytes).await?;
            self.stream.flush().await?;
            let mut header = [0u8; 4];
            self.stream.read_exact(&mut header).await?;
            let length = u32::from_be_bytes(header) as usize;
            ensure!((1..=MAX_FRAME).contains(&length), "invalid frame");
            let mut body = vec![0u8; length];
            self.stream.read_exact(&mut body).await?;
            Ok(body)
        };
        let body = tokio::time::timeout(limit, exchange)
            .await
            .map_err(|_| anyhow!("no reply in {} s", limit.as_secs()))??;
        let response: Response =
            serde_json::from_slice(&body).context("invalid response")?;
        ensure!(response.request_id == request_id, "wrong request id");
        Ok(response.outcome)
    }

    /// A call whose refusal is an error, for the setup.
    pub async fn ask(&mut self, operation: Operation) -> Result<Reply> {
        match self.call(operation, REQUEST_LIMIT).await? {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(code) => Err(Refused(code).into()),
        }
    }
}

/// A refusal of the server with its code.
#[derive(Debug)]
pub struct Refused(pub im_wire::Code);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "refused: {:?}", self.0)
    }
}

impl std::error::Error for Refused {}

pub fn random_token() -> Token {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    Fixed(bytes)
}

pub fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

/// The tokens of one log. They stay in memory only.
pub struct LogKeys {
    pub id: LogId,
    pub read: Token,
    pub write: Token,
}

/// Makes one chat log, paid with `token`.
pub async fn create_log(
    conn: &mut Conn,
    token: AccessToken,
) -> Result<LogKeys> {
    let (read, write, manage) =
        (random_token(), random_token(), random_token());
    let reply = conn
        .ask(Operation::CreateLog {
            enrollment: None,
            token: Some(token),
            read_hash: hash(&read),
            write_hash: hash(&write),
            manage_hash: hash(&manage),
            kind: None,
        })
        .await?;
    let Reply::Log { log } = reply else {
        bail!("CreateLog: unexpected reply");
    };
    Ok(LogKeys { id: log, read, write })
}

fn blinds(count: usize) -> Result<(Vec<Blinded>, Vec<BlindState>)> {
    let mut blinded = Vec::with_capacity(count);
    let mut states = Vec::with_capacity(count);
    for _ in 0..count {
        let (one, state) = im_token::blind(&mut OsRng)?;
        blinded.push(one);
        states.push(state);
    }
    Ok((blinded, states))
}

/// The public chat keys of the server and the size of a batch.
struct Keys {
    publics: Vec<(KeyId, PublicKey)>,
    batch: u32,
}

async fn token_keys(conn: &mut Conn) -> Result<Keys> {
    let Reply::TokenKeys { list, publics, batch } =
        conn.ask(Operation::TokenKeys {}).await?
    else {
        bail!("TokenKeys: unexpected reply");
    };
    ensure!(batch > 0, "TokenKeys: no batch");
    let publics = list
        .keys
        .iter()
        .zip(publics)
        .filter(|(key, _)| key.kind == TokenKind::Chat)
        .map(|(key, public)| (key.id, public))
        .collect();
    Ok(Keys { publics, batch })
}

/// Unblinds a batch on the blocking pool: a batch of 500 is a long
/// computation.
async fn unblind(
    keys: &Keys,
    states: Vec<BlindState>,
    reply: Reply,
) -> Result<Vec<AccessToken>> {
    let (evaluated, proof, key) = match reply {
        Reply::Registered { evaluated, proof, key }
        | Reply::Issued { evaluated, proof, key } => {
            (evaluated, proof, key)
        }
        _ => bail!("unexpected reply to a batch"),
    };
    let public = keys
        .publics
        .iter()
        .find(|(id, _)| *id == key)
        .map(|(_, public)| public.clone())
        .context("a batch of an unknown key")?;
    let tokens = tokio::task::spawn_blocking(move || {
        im_token::finalize_batch(states, &evaluated, &proof, &public)
    })
    .await??;
    Ok(tokens
        .into_iter()
        .map(|token| AccessToken { key, token })
        .collect())
}

/// Gets `want` chat tokens: each right is redeemed, then its
/// registration takes batches with `Issue` until its budget ends. The
/// result has fewer tokens when the rights end first.
pub async fn chat_tokens(
    conn: &mut Conn,
    rights: &[Token],
    want: usize,
) -> Result<Vec<AccessToken>> {
    let keys = token_keys(conn).await?;
    let batch = keys.batch as usize;
    let mut tokens = Vec::with_capacity(want);
    for right in rights {
        if tokens.len() >= want {
            break;
        }
        let secret = random_token();
        let (blinded, states) =
            tokio::task::spawn_blocking(move || blinds(batch)).await??;
        let reply = conn
            .ask(Operation::Redeem {
                right: right.clone(),
                secret: secret.clone(),
                blinded,
            })
            .await?;
        tokens.extend(unblind(&keys, states, reply).await?);
        while tokens.len() < want {
            let (blinded, states) =
                tokio::task::spawn_blocking(move || blinds(batch))
                    .await??;
            let operation = Operation::Issue {
                secret: secret.clone(),
                kind: TokenKind::Chat,
                blinded,
            };
            match conn.ask(operation).await {
                Ok(reply) => {
                    tokens.extend(unblind(&keys, states, reply).await?)
                }
                // the budget of this registration is used
                Err(error)
                    if error.downcast_ref::<Refused>().is_some_and(
                        |refused| refused.0 == im_wire::Code::Quota,
                    ) =>
                {
                    break
                }
                Err(error) => return Err(error),
            }
        }
    }
    tokens.truncate(want);
    Ok(tokens)
}
