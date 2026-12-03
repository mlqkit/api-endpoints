# 更新日志

## 0.1.0 — 2026-12-03

首个版本。

- 识别 Spring MVC、JAX-RS、Feign：类级 / 方法级映射、多路径、`method` 属性、Kotlin。
- 展开常量拼接：同文件的 `PREFIX + "/{id}"`，以及跨文件的 `ApiPaths.BASE`。
- 工具窗口按「模块 › 控制器」浏览，输入即过滤，回车跳到方法声明；「本模块」只看当前文件所在模块。
- `Ctrl+Alt+Q` 快速查找；接口同时进入随处搜索、`.http` 补全和 Open in HTTP Client。
- 跳过 `target`、`build`、`node_modules` 等产物目录和以 `.` 开头的隐藏目录。
- 增量解析：保存一个文件只重新解析那一个；源码变化自动刷新。
- 界面跟随 IDE 语言（中文 / English）。
- 只读项目源码：`project.read` + `editor.read`（取当前文件路径），可选 `events`。
