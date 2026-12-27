# MTA:SA Lua for Zed

Multi Theft Auto: San Andreas support for the [Zed](https://zed.dev) editor.

The extension adds a **Lua (MTA:SA)** language backed by the Lua Language Server (LuaLS) and the community [MTA:SA LuaCATS definitions](https://github.com/IIYAMA12/mta-annotations-for-lua-language-server).

## Features

- Completion for MTA:SA server, client, and shared functions
- Signature help and hover documentation, including links to the MTA wiki
- Typed parameters and return values, enums, and `addEventHandler` event handlers
- Diagnostics for wrong or missing arguments and mismatched types
- Go to definition, references, and formatting through LuaLS
- Inlay hints (requires the Zed setting below)

## Installation

### From Zed Extensions

Search for **MTA:SA Lua** in the Extensions view and install it.

The extension is not yet listed in the Zed extension registry; use the source installation below until it is.

### From source

1. Install [Rust](https://rustup.rs) and the WebAssembly target:

   ```sh
   rustup target add wasm32-wasip2
   ```

   Restart Zed after installing Rust if Zed was already running.
2. Open the Extensions view (`zed: extensions`) and click **Install Dev Extension**. Select this repository.
3. Add the configuration below to Zed.

## Required configuration

Both this extension and the official Lua extension register `.lua` files. Tell Zed to use **Lua (MTA:SA)** for your tasks:

```json
{
  "file_types": {
    "Lua (MTA:SA)": ["lua"]
  },
  "languages": {
    "Lua (MTA:SA)": {
      "inlay_hints": { "enabled": true }
    }
  }
}
```

Put this in your user settings (`~/.config/zed/settings.json` on Linux) to make all `.lua` files open as Lua (MTA:SA), or in a project's `.zed/settings.json` to scope it to that project.

- `file_types` is required. Without it, `.lua` files remain assigned to standard Lua and this extension does not run.
- `inlay_hints` is optional. Zed disables inlay hints by default, and an extension cannot enable editor settings.

The official **Lua** extension can stay installed and will continue to handle any `.lua` file you switch back to **Lua** manually.

## How it works

- On first use, the extension downloads a LuaLS release and the MTA:SA definitions into Zed's extension data directory. An internet connection is needed once.
- The definitions are refreshed at most once a day. If a refresh fails, the cached copy is used.
- LuaLS is configured for Lua 5.1 with the definitions loaded as a workspace library and hints enabled.
- A `.luarc.json` in the project root takes precedence over this generated configuration, so project-specific LuaLS settings still work.
- To override the LuaLS binary, configure `lsp.mtasa-lua-language-server.binary.path` and `.arguments` in Zed settings. A `lua-language-server` on `PATH` is used before downloading one.

## Known limitations

- MTA:SA OOP calls such as `vehicle:getSpeed()` are not typed; only the global function API is covered.
- Server and client definitions are loaded together. Client-only functions are not flagged in server scripts and vice versa.
- Definitions are type information, not runtime validation. This extension does not start or test an MTA server.
- Error messages and maintenance are provided on a best-effort basis by the upstream definitions project.

## Development

```sh
cargo test
cargo build --release --target wasm32-wasip2
```

Install the repository as a dev extension in Zed to test changes. See the [Zed extension docs](https://zed.dev/docs/extensions/developing-extensions).

## Credits and licence

- Lua language configuration and Tree-sitter queries are derived from the [Zed Lua extension](https://github.com/zed-extensions/lua), Apache-2.0. See [NOTICE](NOTICE).
- MTA:SA definitions are downloaded at runtime from [IIYAMA12/mta-annotations-for-lua-language-server](https://github.com/IIYAMA12/mta-annotations-for-lua-language-server) and are not bundled in this repository.
- This extension is licensed under the Apache License 2.0. See [LICENSE](LICENSE).
