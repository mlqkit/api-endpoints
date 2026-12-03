# API Endpoints

在 OpenIDEA 里找出项目中的 HTTP 接口，浏览、搜索并一键跳到声明处。

适用于 Spring MVC / Spring Boot 单体与微服务、Spring Cloud Feign，以及 JAX-RS。
类似 IntelliJ 的 RESTful Toolkit，但接口同时交给 IDE 本身使用：随处搜索、`.http`
补全和 HTTP 客户端都能直接用。

## 如何使用

- **`Ctrl+Alt+Q`**：弹出搜索框，输入路径 / 类名 / 方法名，↑↓ 选择，回车跳到方法声明。
- **右侧工具窗口 API Endpoints**：按「模块 › 控制器」浏览，输入即过滤，点击跳转；
  点「本模块」只看当前文件所属的模块。
- **双击 Shift**：切到 **Endpoints** 分区，按 URL 找接口。
- **`.http` 文件**：URL 自动补全；编辑器行号槽的 **Open in HTTP Client** 生成请求。

安装后在 **设置 › 插件** 中授权即可使用，无需配置。

> 快捷键默认 `Ctrl+Alt+Q`（macOS `⌘⌥Q`），被占用时在 **设置 › 按键映射** 里给
> `API Endpoints: Go to Endpoint…` 重绑即可，也可以一个动作绑多个键。想用 `Ctrl+Alt+/`
> 请手动录制——0.1.56 的清单默认值不支持标点键名（已知问题）。

## 识别规则

- **Spring MVC**：类上 `@RestController` / `@Controller`（或类级 `@RequestMapping`），
  方法上 `@GetMapping` / `@PostMapping` / `@PutMapping` / `@DeleteMapping` /
  `@PatchMapping` / `@RequestMapping`。
- **JAX-RS**：`@Path` 加 `@GET` / `@POST` / `@PUT` / `@DELETE` / `@PATCH` / `@HEAD` / `@OPTIONS`。
- **Feign**：`@FeignClient(name = "user-service", path = "/inner")` 接口及其方法映射，
  在工具窗口和搜索里单独标注目标服务。
- 路径 = 类级前缀 + 方法路径；支持 `value` / `path`、`{"/a", "/b"}` 多路径、
  `method = RequestMethod.GET`、`method = {GET, POST}`、Kotlin `value = [...]`。
- 常量拼接会展开：同文件的 `String PREFIX = "/user"`，以及跨文件的
  `ApiPaths.BASE`（按类名找到定义它的文件）。
- 注释、字符串里的注解不会被当成接口。
- Java 与 Kotlin 源码都会扫描。

## 模块与忽略目录

工具窗口的顶层分组是「模块」：源码归属于最近的 `pom.xml` / `build.gradle` /
`build.gradle.kts`。单体项目就只有一项（项目根目录名），微服务会按子模块分开。

以下目录不会被扫描（相对项目根目录判断）：

- 以 `.` 开头的隐藏目录：`.git`、`.idea`、`.merge_tooling` 等合并/备份工具目录；
- 构建与依赖产物：`target`、`build`、`out`、`bin`、`dist`、`node_modules`、`_orig`。

## 权限

插件只读项目源码，安装时会请求：

| 能力 | 风险 | 用途 |
| --- | --- | --- |
| `project.read` | 低 | 用 IDE 的 Find in Files 找出带映射注解的源码文件，再逐个读取解析。仅读取，不修改。 |
| `editor.read` | 低 | 只读取当前编辑器所在文件的路径，用来判断它属于哪个模块，供「只看当前模块」过滤。 |
| `events`（可选） | 低 | 监听源码文件变化，只让改动过的文件重新解析并自动刷新。拒绝后仍可手动刷新。 |

插件**不申请**网络（`net:`）、进程（`process:`）、写文件（`project.write`、`fs.write`）、
剪贴板、`ide.commands`，也不读取或修改编辑器内容（只取文件路径）。生成 HTTP 请求由 IDE 的
HTTP 客户端完成，插件只提供路由信息。

## 扫描上限与缓存

- 单次最多 600 个文件、10 000 条接口；超出时状态栏提示「结果已截断」。
- 解析是增量的：每个文件的结果单独缓存，保存一个文件只重新解析那一个。
- `API Endpoints: Refresh` 强制重扫；`Ctrl+Alt+Q` 与工具窗口共用缓存，不会重复扫描。

## 已知限制

- Kotlin 字符串模板（`"$PREFIX/x"`）不展开。
- 父类 / 接口上定义、子类不重复写的 `@RequestMapping` 不继承（Spring 5.1 起允许，但少见）。
- 只扫描源码：网关 YAML 路由、OpenAPI 描述文件不在范围内。
- 不做路径参数校验，也不解析 `produces` / `consumes`。

## 从源码构建

需要 Rust（`wasm32-wasip2` target）与 OpenIDEA 0.1.56 或更新版本。

```sh
rustup target add wasm32-wasip2
cargo test                                   # 解析器单测，不需要 IDE
cargo build --release --target wasm32-wasip2 # 组件
mkdir -p dist && cp target/wasm32-wasip2/release/openidea_api_endpoints.wasm dist/plugin.wasm
```

安装到 IDE：

- **设置 › 插件 › 从磁盘安装插件…** 选择本文件夹；或
- 用 [官方 CLI](https://openidea.sh/zh/plugins/quickstart)：
  `openidea-plugin build && openidea-plugin link`，在 设置 › 插件 里授权。

`openidea-plugin pack . --key <key> --publisher mlqk` 可生成签名的
`mlqk.api-endpoints-<version>.oiplugin`。

SDK 以内置副本的形式放在 `sdk/openidea-plugin`（见 [NOTICE.md](NOTICE.md)），
因此无需克隆 460 MB 的 IDE 仓库即可编译。

## 许可证

[Apache-2.0](LICENSE)。第三方组件与来源见 [NOTICE.md](NOTICE.md)。
