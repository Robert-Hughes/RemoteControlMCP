use rmcp::model::{Implementation, ServerCapabilities, ServerInfo};

pub const PING_RESPONSE: &str = "pong";
// Keep this short: the ChatGPT MCP connector can truncate long initialise instructions.
pub const BOOTSTRAP_INSTRUCTIONS: &str = "Call the get_instructions tool once to get full instructions on how to use this MCP server; the instructions are stable, so there is no need to call it again.";

pub fn server_info(name: &str, version: &str) -> ServerInfo {
    ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
        .with_server_info(Implementation::new(name, version))
        .with_instructions(BOOTSTRAP_INSTRUCTIONS.to_string())
}
