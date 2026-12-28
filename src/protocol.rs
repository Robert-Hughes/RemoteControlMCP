use base64::{Engine, prelude::BASE64_STANDARD};
use rmcp::model::{Icon, Implementation, ServerCapabilities, ServerInfo};

#[derive(Clone, Copy)]
pub enum DeviceIcon {
    #[cfg(any(not(target_os = "android"), test))]
    Desktop,
    #[cfg(any(target_os = "android", test))]
    Android,
}
impl DeviceIcon {
    fn bytes(self) -> &'static [u8] {
        match self {
            #[cfg(any(not(target_os = "android"), test))]
            Self::Desktop => include_bytes!("../assets/mcp-desktop-icon.png"),
            #[cfg(any(target_os = "android", test))]
            Self::Android => include_bytes!("../assets/mcp-android-icon.png"),
        }
    }

    fn icon(self) -> Icon {
        Icon::new(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(self.bytes())
        ))
        .with_mime_type("image/png")
        .with_sizes(vec!["256x256".into()])
    }
}

pub const PING_RESPONSE: &str = "pong";
// Keep this short: the ChatGPT MCP connector can truncate long initialise instructions.
pub const BOOTSTRAP_INSTRUCTIONS: &str = "Call the get_instructions tool once to get full instructions on how to use this MCP server; the instructions are stable, so there is no need to call it again.";

pub fn server_info(name: &str, version: &str, icon: DeviceIcon) -> ServerInfo {
    ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
        .with_server_info(Implementation::new(name, version).with_icons(vec![icon.icon()]))
        .with_instructions(BOOTSTRAP_INSTRUCTIONS.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_icons_are_distinct_embedded_pngs_in_initialize_metadata() {
        let desktop = server_info("remote-control-mcp", "test", DeviceIcon::Desktop);
        let android = server_info("remote-control-mcp-android", "test", DeviceIcon::Android);
        for (info, device, name) in [
            (desktop, DeviceIcon::Desktop, "remote-control-mcp"),
            (android, DeviceIcon::Android, "remote-control-mcp-android"),
        ] {
            let json = serde_json::to_value(info).unwrap();
            assert_eq!(json["serverInfo"]["name"], name);
            assert_eq!(json["serverInfo"]["version"], "test");
            let icon = &json["serverInfo"]["icons"][0];
            assert_eq!(icon["mimeType"], "image/png");
            assert_eq!(icon["sizes"][0], "256x256");
            assert!(icon.get("theme").is_none());
            let payload = icon["src"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap();
            let bytes = BASE64_STANDARD.decode(payload).unwrap();
            assert_eq!(bytes, device.bytes());
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 256);
            assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 256);
        }
        assert_ne!(DeviceIcon::Desktop.bytes(), DeviceIcon::Android.bytes());
    }
}
