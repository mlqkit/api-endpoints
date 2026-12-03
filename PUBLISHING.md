# 发布说明

这个仓库就是插件本身：`plugin.toml` 在根目录，`openidea-plugin` 可以直接对它打包。
上架走社区登记仓库 [l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)。

发布者前缀是 **`mlqk`**（对应 `https://mlqk.com.cn`），插件 id 为
`mlqk.api-endpoints`；发布者只能签自己前缀的插件。

## 一次性准备

### 1. 生成发布者密钥

只做一次。拿到这个文件的人就能以你的身份发布，丢了就要走吊销流程。

本机已经生成好了：私钥在 `E:ust\openidea\keys\mlqk.key`（仓库外），公钥是
`tG+IJjOxbsn60Ke2pl4JCF2p2fouQgs3BC0UHU8lQMQ=`。**请尽快把私钥备份到安全的地方。**

```sh
openidea-plugin keygen mlqk.key
```

它会打印**公钥**（`publishers/mlqk.toml` 要用），并把私钥写进 `mlqk.key`。
建议放在仓库**外面**（例如 `../keys/mlqk.key`）并备份；仓库的 `.gitignore`
已经挡住 `*.key`。

### 2. 建 GitHub 仓库

把本目录作为仓库根推上去（`sdk/openidea-plugin` 一并提交，见 `NOTICE.md`）。
登记仓库要求：公开、开源许可证（这里是 Apache-2.0）、包由这份源码构建。

## 每个版本

1. 改 `plugin.toml` 的 `version` 与 `change-notes`，在 `CHANGELOG.md` 加一节。
2. 测试并构建：

   ```sh
   cargo test
   openidea-plugin build            # 编译 + 校验 + 写 dist/plugin.wasm
   ```

3. 签名打包：

   ```sh
   openidea-plugin pack . --key ../keys/mlqk.key --publisher mlqk
   # → mlqk.api-endpoints-0.1.0.oiplugin
   shasum -a 256 mlqk.api-endpoints-0.1.0.oiplugin   # Windows: certutil -hashfile <file> SHA256
   ```

4. 在 GitHub 上建 release（tag `v0.1.0`），把 `.oiplugin` 作为附件上传，
   记下上面的 SHA-256。

5. 向登记仓库开 PR。

## 登记仓库的 PR

第一次需要两个文件。

`publishers/mlqk.toml`：

```toml
name = "码力全开工作室"
owners = ["mlqkit"]                   # 可以修改这些条目的 GitHub 用户
keys = ["tG+IJjOxbsn60Ke2pl4JCF2p2fouQgs3BC0UHU8lQMQ="]   # 换密钥时新公钥放前面，旧公钥保留
revoked-keys = []
```

`plugins/mlqk.api-endpoints.toml`：

```toml
repository = "https://github.com/mlqkit/api-endpoints"
suggest = ["pom.xml", "build.gradle.kts", "build.gradle"]

[[versions]]
version = "0.1.0"
package = "https://github.com/mlqkit/api-endpoints/releases/download/v0.1.0/mlqk.api-endpoints-0.1.0.oiplugin"
sha256 = "84fb5b2171a42d52764cf09526d2ad9d7abd47e802bbe7733760050860a0cfa1"
```

`suggest` 让打开 Spring 项目的人在「Suggested for This Project」里看到它，最多 8 项。

发新版本时只加一个 `[[versions]]` 表，旧版本保留（每个版本记录它需要的插件 API，
旧 IDE 会装它还能加载的最新版本）。删除文件即下架，已安装的副本继续可用。

## 更新如何进行

- CI 下载包、核对 SHA-256、用最新 release 跑 `openidea-plugin check`、用发布者公钥验签，
  然后生成索引；OpenIDEA 一小时内把索引合并进市场。
- IDE 每天读一次索引，也可在 **设置 › 插件** 齿轮菜单里 **重新扫描插件** 立即读取。
- 不新增能力、且用同一把钥匙（或被背书过的钥匙）签名的更新，沿用已有授权静默安装。

## 换钥匙与吊销

换钥匙时新钥匙放 `keys` 前面，并让旧钥匙背书，用户更新时不会被要求确认签名者变更：

```sh
openidea-plugin endorse "<新公钥>" --key mlqk.key --publisher mlqk
```

```toml
keys = ["<新公钥>", "<旧公钥>"]
[endorsements]
"<新公钥>" = { key = "<旧公钥>", signature = "<endorse 打印的签名>" }
```

钥匙丢失或泄露，在登记仓库开 issue 申请吊销；之后用新钥匙签的包需要用户确认一次。
