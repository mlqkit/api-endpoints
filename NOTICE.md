# Third-party notices

## OpenIDEA plugin SDK — `sdk/openidea-plugin`

A vendored copy of the Rust plugin SDK from
[`l0ng-ai/openidea`](https://github.com/l0ng-ai/openidea), at tag `v0.1.56`
(path `sdk/rust/openidea-plugin`).

It is bundled so that `git clone` + `cargo build` works without downloading the
full (~460 MB) IDE repository. The copy is unmodified; when the plugin targets a
newer plugin API, replace this directory with the SDK from that release.

License: Apache-2.0. The SDK's own `Cargo.toml` records `license = "Apache-2.0"`;
the full license text is in [`LICENSE`](LICENSE).

## OpenIDEA plugin API — `sdk/openidea-plugin/wit`

The WIT interface definitions in the SDK (`openidea:plugin@1.19.0`) are part of
the same Apache-2.0 source.
