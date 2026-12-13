//! 代理支持模块
//! 支持 SOCKS5 和 HTTP CONNECT 代理连接
//! 用于通过代理服务器连接云中继

use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use base64::Engine;

/// 代理配置
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// 代理类型
    pub proxy_type: ProxyType,
    /// 代理服务器地址
    pub addr: String,
    /// 认证信息
    pub auth: Option<(String, String)>,
}

/// 代理类型
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProxyType {
    /// SOCKS5 代理
    Socks5,
    /// HTTP CONNECT 代理
    HttpConnect,
}

/// 通过代理连接目标地址
pub async fn connect_via_proxy(
    target_addr: &str,
    proxy_config: &ProxyConfig,
) -> anyhow::Result<TcpStream> {
    // 连接到代理服务器
    let proxy_stream = TcpStream::connect(&proxy_config.addr).await?;
    let mut stream = proxy_stream;

    match proxy_config.proxy_type {
        ProxyType::Socks5 => socks5_handshake(&mut stream, target_addr, &proxy_config.auth).await?,
        ProxyType::HttpConnect => http_connect_handshake(&mut stream, target_addr, &proxy_config.auth).await?,
    }

    tracing::info!("通过 {} 代理连接到 {}", 
        match proxy_config.proxy_type {
            ProxyType::Socks5 => "SOCKS5",
            ProxyType::HttpConnect => "HTTP CONNECT",
        },
        target_addr
    );

    Ok(stream)
}

/// SOCKS5 握手
async fn socks5_handshake(
    stream: &mut TcpStream,
    target_addr: &str,
    auth: &Option<(String, String)>,
) -> anyhow::Result<()> {
    // 构造问候消息
    let greeting = match auth {
        Some((_, _)) => vec![0x05, 0x02, 0x00, 0x02], // 支持无认证和用户名/密码认证
        None => vec![0x05, 0x01, 0x00], // 仅支持无认证
    };

    stream.write_all(&greeting).await?;

    let mut resp = [0u8; 2];
    stream.read_exact(&mut resp).await?;

    if resp[0] != 0x05 {
        return Err(anyhow::anyhow!("不是 SOCKS5 代理"));
    }

    // 如果需要认证
    if resp[1] == 0x02 {
        let (username, password) = auth.as_ref()
            .ok_or_else(|| anyhow::anyhow!("代理需要认证但未提供凭据"))?;

        // 用户名/密码认证
        let username_bytes = username.as_bytes();
        let password_bytes = password.as_bytes();

        if username_bytes.len() > 255 || password_bytes.len() > 255 {
            return Err(anyhow::anyhow!("用户名或密码过长"));
        }

        let mut auth_req = Vec::with_capacity(3 + username_bytes.len() + password_bytes.len());
        auth_req.push(0x01); // 版本
        auth_req.push(username_bytes.len() as u8);
        auth_req.extend_from_slice(username_bytes);
        auth_req.push(password_bytes.len() as u8);
        auth_req.extend_from_slice(password_bytes);

        stream.write_all(&auth_req).await?;

        let mut auth_resp = [0u8; 2];
        stream.read_exact(&mut auth_resp).await?;

        if auth_resp[1] != 0x00 {
            return Err(anyhow::anyhow!("SOCKS5 认证失败"));
        }
    } else if resp[1] != 0x00 {
        return Err(anyhow::anyhow!("SOCKS5 不支持的认证方式: {}", resp[1]));
    }

    // 发送连接请求
    let target: SocketAddr = target_addr.parse()
        .map_err(|e| anyhow::anyhow!("目标地址解析失败: {}", e))?;

    let mut connect_req = vec![0x05, 0x01, 0x00]; // VER, CMD=CONNECT, RSV
    match target {
        SocketAddr::V4(addr) => {
            connect_req.push(0x01); // ATYP=IPv4
            connect_req.extend_from_slice(&addr.ip().octets());
            connect_req.extend_from_slice(&addr.port().to_be_bytes());
        }
        SocketAddr::V6(addr) => {
            connect_req.push(0x04); // ATYP=IPv6
            connect_req.extend_from_slice(&addr.ip().octets());
            connect_req.extend_from_slice(&addr.port().to_be_bytes());
        }
    }

    stream.write_all(&connect_req).await?;

    // Bug N-03 修复(方案B): 完整的 SOCKS5 响应解析 (RFC 1928).
    // 原 implementation 读取固定 10 字节, 仅支持 IPv4 (ATYP=0x01).
    // 现支持 IPv4/IPv6/域名三种地址类型, 每次使用 read_exact 确保完整.
    // 响应格式: [VER(1)][REP(1)][RSV(1)][ATYP(1)][BND.ADDR(变长)][BND.PORT(2)]
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await?;

    if header[0] != 0x05 {
        return Err(anyhow::anyhow!("SOCKS5 响应版本错误: {}", header[0]));
    }
    if header[1] != 0x00 {
        return Err(anyhow::anyhow!("SOCKS5 连接失败: 错误码 {}", header[1]));
    }

    // 根据 ATYP 读取剩余的绑定地址和端口
    let atyp = header[3];
    match atyp {
        0x01 => {
            // IPv4: 4 字节地址 + 2 字节端口
            let mut rest = [0u8; 6];
            stream.read_exact(&mut rest).await?;
        }
        0x03 => {
            // 域名: 1 字节长度 + 域名 + 2 字节端口
            let mut len_buf = [0u8; 1];
            stream.read_exact(&mut len_buf).await?;
            let domain_len = len_buf[0] as usize;
            let mut rest = vec![0u8; domain_len + 2];
            stream.read_exact(&mut rest).await?;
        }
        0x04 => {
            // IPv6: 16 字节地址 + 2 字节端口
            let mut rest = [0u8; 18];
            stream.read_exact(&mut rest).await?;
        }
        _ => {
            return Err(anyhow::anyhow!("SOCKS5 未知 ATYP: {}", atyp));
        }
    }

    Ok(())
}

/// HTTP CONNECT 握手
async fn http_connect_handshake(
    stream: &mut TcpStream,
    target_addr: &str,
    auth: &Option<(String, String)>,
) -> anyhow::Result<()> {
    let mut request = format!("CONNECT {} HTTP/1.1\r\nHost: {}\r\n", target_addr, target_addr);

    // 添加代理认证
    if let Some((username, password)) = auth {
        let credentials = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", username, password));
        request.push_str(&format!("Proxy-Authorization: Basic {}\r\n", credentials));
    }

    request.push_str("\r\n");

    stream.write_all(request.as_bytes()).await?;

    // Bug N-04 修复(方案B): 使用 BufReader 缓冲读取, 循环读取直到遇到 \r\n\r\n.
    // 原实现使用单次 read(), TCP 分片会导致响应不完整, 解析失败.
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let mut reader = tokio::io::BufReader::new(stream);
    let mut response = String::new();

    // 循环读取行直到遇到空行 (\r\n), 表示 HTTP 头结束
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 {
            return Err(anyhow::anyhow!("代理连接关闭, 响应不完整"));
        }
        response.push_str(&line);
        // 空行 (\r\n) 表示 HTTP 头结束
        if line == "\r\n" || line == "\n" {
            break;
        }
        // 防止异常服务器返回超长响应
        if response.len() > 16384 {
            return Err(anyhow::anyhow!("代理响应头过长 (>16KB), 可能服务器异常"));
        }
    }

    if !response.starts_with("HTTP/1.") {
        return Err(anyhow::anyhow!("无效的 HTTP 响应"));
    }

    // 检查状态码
    let status_line = response.lines().next().unwrap_or("");
    if !status_line.contains("200") {
        return Err(anyhow::anyhow!("HTTP CONNECT 失败: {}", status_line));
    }

    Ok(())
}
