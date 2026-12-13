//! UPnP 自动端口映射模块
//! 使用 igd-next crate 实现路由器 UPnP 端口映射
//! 让 NAT 后的房主可以自动开放端口实现直连

use std::net::{Ipv4Addr, SocketAddr};

/// UPnP 端口映射协议
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UpnpProtocol {
    Tcp,
    Udp,
}

/// 尝试通过 UPnP 映射端口
/// 成功返回映射后的公网地址
/// Bug N-08 修复(方案B): 将所有阻塞的 igd_next 调用放入 spawn_blocking,
/// 避免阻塞 tokio 运行时. 设置超时防止 UPnP 发现和映射耗时过长.
pub async fn try_map_port(
    internal_port: u16,
    external_port: u16,
    protocol: UpnpProtocol,
) -> anyhow::Result<SocketAddr> {
    // Bug N-08 修复: 使用 spawn_blocking 包装阻塞的 igd_next 调用, 设置 30 秒超时
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        tokio::task::spawn_blocking(move || -> anyhow::Result<SocketAddr> {
            let gateway = igd_next::search_gateway(igd_next::SearchOptions::default())
                .map_err(|e| anyhow::anyhow!("UPnP 网关搜索失败: {}", e))?;

            let proto = match protocol {
                UpnpProtocol::Tcp => igd_next::PortMappingProtocol::TCP,
                UpnpProtocol::Udp => igd_next::PortMappingProtocol::UDP,
            };

            let local_addr = get_local_ip_for_gateway(&gateway)?;
            let local_socket = SocketAddr::new(std::net::IpAddr::V4(local_addr), internal_port);

            gateway.add_port(
                proto,
                external_port,
                local_socket,
                3600, // 租期 1 小时
                "ZestToYou-Netplay",
            ).map_err(|e| anyhow::anyhow!("UPnP 端口映射失败: {}", e))?;

            // add_port 成功后，获取外部 IP 并构造外部地址
            // NP-21 修复: get_external_ip 失败时清理已创建的端口映射, 避免映射泄漏
            let external_ip = match gateway.get_external_ip() {
                Ok(ip) => ip,
                Err(e) => {
                    tracing::warn!("获取公网 IP 失败, 清理已创建的端口映射: {}", e);
                    if let Err(cleanup_err) = gateway.remove_port(proto, external_port) {
                        tracing::error!("清理 UPnP 端口映射失败: {}", cleanup_err);
                    }
                    return Err(anyhow::anyhow!("获取公网 IP 失败: {}", e));
                }
            };

            let external_addr = SocketAddr::new(external_ip, external_port);

            tracing::info!(
                "UPnP 映射成功: 外部 {} → 内部 {}:{}",
                external_addr, local_addr, internal_port
            );

            Ok(external_addr)
        }),
    )
    .await;

    match result {
        Ok(Ok(Ok(addr))) => Ok(addr),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(e)) => Err(anyhow::anyhow!("UPnP 映射任务 join 失败: {}", e)),
        Err(_) => {
            tracing::warn!("UPnP 映射超时 (30s), 可能路由器不支持 UPnP");
            Err(anyhow::anyhow!("UPnP 映射超时 (30s)"))
        }
    }
}

/// 移除 UPnP 端口映射
/// Bug N-08 修复(方案B): 使用 spawn_blocking 包装阻塞调用
/// NP-18 修复: 添加 10 秒超时, 防止路由器无响应时 unmap_port 永久阻塞
pub async fn unmap_port(
    external_port: u16,
    protocol: UpnpProtocol,
) -> anyhow::Result<()> {
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let gateway = igd_next::search_gateway(igd_next::SearchOptions::default())
                .map_err(|e| anyhow::anyhow!("UPnP 网关搜索失败: {}", e))?;

            let proto = match protocol {
                UpnpProtocol::Tcp => igd_next::PortMappingProtocol::TCP,
                UpnpProtocol::Udp => igd_next::PortMappingProtocol::UDP,
            };

            gateway.remove_port(proto, external_port)
                .map_err(|e| anyhow::anyhow!("UPnP 端口移除失败: {}", e))?;

            tracing::info!("UPnP 端口映射已移除: {}", external_port);
            Ok(())
        }),
    )
    .await;

    match result {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(e)) => Err(anyhow::anyhow!("UPnP 移除任务 join 失败: {}", e)),
        Err(_) => {
            tracing::warn!("UPnP 移除端口映射超时 (10s)");
            Err(anyhow::anyhow!("UPnP 移除端口映射超时 (10s)"))
        }
    }
}

/// 检测路由器是否支持 UPnP
/// Bug N-08 修复(方案B): 使用 spawn_blocking 包装阻塞调用
pub async fn is_upnp_available() -> bool {
    let result = tokio::task::spawn_blocking(|| {
        match igd_next::search_gateway(igd_next::SearchOptions::default()) {
            Ok(_) => {
                tracing::info!("UPnP 可用");
                true
            }
            Err(e) => {
                tracing::debug!("UPnP 不可用: {}", e);
                false
            }
        }
    })
    .await;

    match result {
        Ok(available) => available,
        Err(e) => {
            tracing::debug!("UPnP 检测任务 join 失败: {}", e);
            false
        }
    }
}

/// 获取公网 IP 地址
/// Bug N-08 修复(方案B): 使用 spawn_blocking 包装阻塞调用
pub async fn get_external_ip() -> anyhow::Result<Ipv4Addr> {
    tokio::task::spawn_blocking(|| -> anyhow::Result<Ipv4Addr> {
        let gateway = igd_next::search_gateway(igd_next::SearchOptions::default())
            .map_err(|e| anyhow::anyhow!("UPnP 网关搜索失败: {}", e))?;

        let ip = gateway.get_external_ip()
            .map_err(|e| anyhow::anyhow!("获取公网 IP 失败: {}", e))?;

        match ip {
            std::net::IpAddr::V4(v4) => {
                tracing::info!("UPnP 获取公网 IP: {}", v4);
                Ok(v4)
            }
            std::net::IpAddr::V6(v6) => {
                tracing::info!("UPnP 获取公网 IPv6: {}, 转换失败", v6);
                Err(anyhow::anyhow!("获取到 IPv6 地址，期望 IPv4"))
            }
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("UPnP 获取 IP 任务 join 失败: {}", e))?
}

/// 获取本机在网关侧的 IP 地址
fn get_local_ip_for_gateway(gateway: &igd_next::Gateway) -> anyhow::Result<Ipv4Addr> {
    // igd-next 的 Gateway.addr 是 SocketAddr 类型
    let gateway_ip = match gateway.addr.ip() {
        std::net::IpAddr::V4(ip) => ip,
        std::net::IpAddr::V6(_) => {
            return Err(anyhow::anyhow!("网关是 IPv6 地址，暂不支持"));
        }
    };

    // 查找与网关同一网段的本机 IP
    for adapter in default_net::get_interfaces() {
        for ipv4 in &adapter.ipv4 {
            let local_ip = ipv4.addr;
            if !local_ip.is_loopback() {
                // 简化判断：如果本机 IP 和网关在同一 /24 网段
                let local_octets = local_ip.octets();
                let gw_octets = gateway_ip.octets();
                if local_octets[0] == gw_octets[0]
                    && local_octets[1] == gw_octets[1]
                    && local_octets[2] == gw_octets[2]
                {
                    return Ok(local_ip);
                }
            }
        }
    }

    Err(anyhow::anyhow!("未找到与网关同网段的本机 IP"))
}
