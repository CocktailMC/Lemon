# Cocktail Lemon

Cocktail Lemon 是 [CocktailMC](https://github.com/CocktailMC) 旗下的 Minecraft Java 版启动器。它使用 Cocktail Teakber 设计系统和同系列的 [Cocktail Tessel](https://github.com/CocktailMC/Tessel) 原生界面框架。Lemon 由 CocktailMC 独立开发，与 Mojang 或 Microsoft 没有关联。

项目面向 Linux、Windows、macOS 和 FreeBSD，当前支持 Linux x86-64，并提供实验性的 Linux ARM64 支持。Rust 负责应用状态、版本扫描、实例配置、下载校验、Java 运行时安装和游戏启动。C++20 直接调用 Tessel 的窗口和绘制接口。启动器无需 Python 或 WebView。

## 许可证

本仓库中由 CocktailMC 开发的 Lemon 代码、构建脚本、测试和原创界面资源采用 [Apache License 2.0](LICENSE)（`Apache-2.0`），署名见 [NOTICE](NOTICE)。上游 Tessel 也采用 [Apache-2.0](https://github.com/CocktailMC/Tessel/blob/ed6c6b0b9f71a2f961b8b31e097f11dbe3d2a3ed/LICENSE)。在“设置 → 关于 → 开源许可”中可离线查看许可正文与署名。

随附字体使用 [SIL Open Font License 1.1](teakber/fonts/OFL.txt)。第三方依赖、另行下载的游戏、加载器和模组保留各自的许可。[Lemon-legacy](https://github.com/CocktailMC/Lemon-legacy) 的历史版本沿用各版本原有授权。

## Cocktail Lemon Studio

窗口采用 Cocktail Lemon Studio 的启动台、实例库、资源中心和设置布局，使用 Teakber 字体和 SVG 图标。默认窗口为 1152 × 720，按原型的 1440 × 900 比例缩放，最小可操作尺寸为 540 × 338。可用区域小于默认窗口时自动最大化。在“设置 → 启动器偏好”中切换明暗主题，或用 `--dark` 启动。字体许可见 [OFL.txt](teakber/fonts/OFL.txt)。

无边框窗口的右上角依次为最小化、最大化或还原、关闭。拖动左侧标志或顶栏空白位置可移动窗口，拖动四边和四角调整大小。支持窗口命中事件的桌面还可以双击顶栏空白位置切换最大化。窗口大小由桌面窗口管理器负责，游戏的全屏和分辨率设置独立保存。

`window_bar.hpp` 处理标题栏命中区域和按钮绘制。导航下划线、页面与窗口动画复用 Tessel 缓存的顶栏和内容，动画结束后回到事件等待。

`src/art.rs` 按需绘制 [实例库](teakber/lemon/library.svg)、[启动台](teakber/lemon/launch.svg)、[资源中心](teakber/lemon/resources.svg) 和 [设置](teakber/lemon/settings.svg) 的静态部分。Rust 复用一张全尺寸画布，按需用 LZ4 无损缓存八种页面背景和最近三个合成画面。每张缓存上限 512 KiB，超出时直接绘制。`src/screens.rs` 生成动态字段和点击区域。`src/ui.rs` 处理交互与后台任务，`teakber.cpp` 合并鼠标移动事件，通过 Tessel 的 `Frame` 绘制控件和位图。动态版的原生前端编译为独立的 `liblemon_ui.so`，静态版复用同一组目标文件。升级 Tessel 时需检查其内部窗口循环、`cachedRaster` 和 `translucent` 接口。

## Linux ARM64 手机

在 Fedora KDE Plasma Mobile 上使用下方的源码构建流程。建议横屏使用，竖屏沿用等比缩放的桌面布局。触屏点击控件，在启动台左右滑动切换实例，在实例库和资源列表上下滑动翻页。内存刻度仍支持拖动。

ARM64 安装原版游戏时使用对应架构的 Temurin JDK，跳过 Mojang 的 Linux x86-64 运行时。对于 Minecraft 1.21.1 等使用标准 LWJGL 的版本，Lemon 从 Maven Central 获取同版本的 Linux ARM64 原生库，按[内置清单](src/install/lwjgl-arm64.txt)校验。未收录的 LWJGL 版本、部分旧版游戏和带有定制原生库的游戏版本暂不支持。Horizon 仅提供 Linux x86-64 版本。启动器支持触控，游戏本身的输入方式由游戏和模组决定。

## 构建和启动

需要 Git、稳定版 Rust 和 Cargo（建议 1.90+）、CMake 3.20+、C++20 编译器、SDL3 和 SDL3_ttf 3.2+ 开发包、Vulkan 1.3 驱动及开发头文件、glslc、fontconfig 和中文字体（推荐文泉驿微米黑）。请在 X11 或 Wayland 桌面运行。Microsoft 登录需要系统浏览器、xdg-open 和可用的本机回环网络。恢复已验证会话还需要 Linux 内核密钥环和 keyutils 提供的 `/usr/bin/keyctl`。首次构建时 CMake 会下载并校验 [zlib](https://zlib.net/) 1.4，单独构建到 `build/lemon/installer/`，供需要精确压缩结果的 Forge 系列安装器使用。

```bash
./build.sh
cargo run
```

Tessel 子模块默认通过 HTTPS 获取。

## Release 与裸包

运行一次 `./build.sh` 准备原生库。以下命令均在 `target/release/lemon` 生成程序，后一次构建会替换同一路径的文件。

| 构建命令 | 链接方式 |
| --- | --- |
| `cargo build --locked --release` | 动态加载 Lemon UI、Tessel、SDL3 和 SDL3_ttf。本地构建使用开发目录，分发请用下方的裸包。 |
| `cargo build --locked --release --features static-ui` | 静态链接 Lemon UI 和 Tessel，运行时使用系统 SDL3 和 SDL3_ttf。 |
| `cargo build --locked --release --features static-sdl` | 另将 SDL3 和 SDL3_ttf 静态链接进程序。构建机需提供两个静态库，可用 `SDL_STATIC_LIB_DIR` 指定目录。 |

在 Linux x86-64 或 ARM64 上，安装 Git 和 Podman 或 Docker 后可直接运行 `./package.sh --bare`。脚本独立准备编译环境，在 `dist/bare/`（ARM64 为 `dist/bare/aarch64/`）下生成两个可分发的 `.tar.xz` 和 `SHA256SUMS`。选择一个包解压，在解压目录运行 `./lemon`。无需安装到系统，支持 `./lemon --install-desktop`。

- **dynamic** 随包提供 Lemon UI、Tessel、SDL3、SDL3_ttf 和安装器专用的 zlib，移动时请保留整个目录。
- **static** 使用 `static-sdl`，目录中只有一个可执行文件和许可文档。安装 Forge 时向独立的临时目录写入专用 zlib，安装结束后随临时目录清理。系统仍需提供 glibc、libstdc++、Vulkan、FreeType、HarfBuzz 和桌面环境。

打包时分别检查两个主程序的原始字节数和两个完整压缩包的大小，每项都必须小于 [HMCL 3.17.3](https://github.com/HMCL-dev/HMCL/releases/tag/v3.17.3) 发布的 JAR（11,655,810 字节）。每个裸包还会在新目录中解压，检查动态依赖并启动真实窗口。

## Linux 自动打包

在 Linux x86-64 或 ARM64 主机上安装 Git 和 Podman 或 Docker，在仓库根目录运行以下命令。首次构建需要联网，编译器和打包工具都在容器内运行。

```bash
./package.sh
out=dist
if [ "$(uname -m)" = aarch64 ]; then out=dist/aarch64; fi
(cd "$out" && sha256sum -c SHA256SUMS)
```

脚本优先使用 Podman，可用 `CONTAINER_ENGINE=docker ./package.sh` 指定 Docker。构建缓存位于 `build/packages/cache/`。四种安装包复用动态版 Release，同时生成以上两种裸包。版本号取自 `Cargo.toml`。x86-64 输出在 `dist/`，ARM64 输出在 `dist/aarch64/`。下表以 x86-64 为例。ARM64 的 RPM 和 AppImage 文件名使用 `aarch64`，DEB 和 Snap 使用 `arm64`。

| 包格式 | 在 `dist/` 中执行 |
| --- | --- |
| RPM | `sudo dnf install ./cocktail-lemon-0.2.0-1.x86_64.rpm` |
| DEB | `sudo apt install ./cocktail-lemon_0.2.0-1_amd64.deb` |
| Snap | `sudo snap install --classic --dangerous ./cocktail-lemon_0.2.0_amd64.snap` |
| AppImage | `chmod +x Cocktail-Lemon-0.2.0-x86_64.AppImage && ./Cocktail-Lemon-0.2.0-x86_64.AppImage` |

RPM、DEB 和 Snap 安装后可从应用菜单或用 `cocktail-lemon` 打开。AppImage 支持 `--install-desktop`。没有可用的 FUSE 挂载时可加 `--appimage-extract-and-run`。Snap 采用 [classic 模式](https://documentation.ubuntu.com/snapcraft/stable/explanation/classic-confinement/)，可访问外部 Java 和已有游戏目录，拥有与普通桌面程序相同的用户权限。本地 Snap 没有商店签名，`--dangerous` 跳过签名要求，请仅安装自己构建或已验证来源的文件。

目标系统需要 glibc 2.36 或更新版本、兼容 GCC 12 的 libstdc++、Vulkan 1.3 驱动、FreeType、HarfBuzz、fontconfig 和中文字体，以及 X11 或 Wayland 桌面。包内含 Tessel、SDL3、SDL3_ttf 和 Forge 安装器专用的 zlib。游戏文件和 Java 运行时由启动器按需安装。

[Linux packages 工作流](https://github.com/CocktailMC/Lemon/actions/workflows/linux-packages.yml) 在推送到 `main`、推送 `v*` 标签或手动运行时构建。版本标签必须与 Cargo 版本一致，例如 `v0.2.0`。从运行详情的 Artifacts 单独下载动态版或静态版裸包，也可以下载包含全部格式及校验文件的 `cocktail-lemon-linux-x86_64` 或 `cocktail-lemon-linux-aarch64`。推送版本标签后，工作流会校验两种架构的 12 个文件，并将它们与合并后的 SHA256SUMS 发布到 GitHub Releases。

## Fedora 和 Enterprise Linux COPR

[tequla/Lemon](https://copr.fedorainfracloud.org/coprs/tequla/Lemon/) 的构建目标包括 Fedora 44、45 和 EPEL 9、10，均覆盖 aarch64 与 x86_64。EL 用户请先启用系统对应的 EPEL 仓库和 DNF COPR 插件。首次安装时执行以下命令，后续更新可随系统升级一起安装。

```bash
sudo dnf copr enable tequla/Lemon
sudo dnf install cocktail-lemon
```

推送到 `main` 时，GitHub 通过 Webhook 通知 COPR。COPR 从 Git 拉取源码，执行 `.copr/Makefile` 的 `srpm` 目标，再分别构建各架构的二进制包。可在 [COPR 构建记录](https://copr.fedorainfracloud.org/coprs/tequla/Lemon/builds/) 查看每个目标的状态和日志。

[GitHub Actions 源码包工作流](https://github.com/CocktailMC/Lemon/actions/workflows/copr.yml) 在推送到 `main` 或手动触发时独立校验并保存 `cocktail-lemon-srpm`，无需在 GitHub 存储 COPR API 密钥。手动运行该工作流仅生成源码包，需要重新发布时请在 COPR 的 Packages 页面选择 Rebuild。

本地安装 glslc 后执行 `bash .copr/srpm.sh` 生成 `dist/copr/*.src.rpm`。源码包包含锁定的 Rust 依赖、Tessel 和校验过的 zlib。Fedora 使用系统 SDL3 和 SDL3_ttf。EL 从源码包离线构建并静态链接这两个库，使用源码构建阶段生成的 SPIR-V 着色器。Release 包含提交时间与短哈希，同一版本的后续构建可由 DNF 更新。

## Linux 桌面与任务栏

运行 `./target/debug/lemon --install-desktop` 将 Cocktail Lemon 添加到当前用户的应用菜单。菜单、Wayland 窗口和 X11 窗口共用应用 ID `io.github.CocktailMC.Lemon` 和[柠檬图标](teakber/lemon/icon.svg)。桌面入口和多尺寸图标安装在 `$XDG_DATA_HOME` 下，默认目录为 `~/.local/share`。入口记录当前可执行文件的绝对路径，移动程序后请重新运行安装命令。

默认的 `--backend auto` 优先使用当前桌面会话对应的显示后端，连接失败时尝试另一个后端。已设置 `SDL_VIDEO_DRIVER` 时，自动模式遵循该设置。在 KDE 应用菜单中右键点击 Cocktail Lemon，可以选择“使用 X11 启动”或“使用 Wayland 启动”。命令行也可以用 `--backend x11` 或 `--backend wayland` 强制指定启动器的显示后端。此选项只影响启动器窗口。

## 首次设置

首次打开时选择游戏根目录。可以选已有的 `.minecraft` 或新的空文件夹。第二步填写本机昵称，并决定是否为新实例分开存放存档和模组。完成后进入实例库。旧配置升级时确认一次目录和偏好，已有实例配置会保留。也可从“设置 → 游戏目录与首次设置”重新打开向导。

实例库自动发现 `versions/<版本>/<版本>.json` 与客户端 JAR。会检查继承链并跳过未完成、缺少父版本或环形继承的条目。单纯作为加载器依赖下载的父版本不会额外生成卡片。新目录显示空实例库。点击“扫描本地”或按 Ctrl+R 可更新列表。已有卡片的名称、内存、收藏和隔离设置保持不变。

在实例库中点击名称选中实例，点击星标收藏。按 `/` 搜索名称、版本或加载器，支持空格分隔多个关键词。可以切换列表或卡片，按最近游玩、版本、名称或内存排序。每页显示三个实例，用滚轮或底部箭头翻页。点击“…”可前往启动台、编辑、复制、导出或移除实例。

点击“安装游戏”打开资源中心。“新建实例”可手动建立配置。“安装”下载对应的原版游戏，“启动”使用选择的账户运行已安装版本。版本选择器列出本地版本和原版 1.21.4、1.21.1、1.20.1。在“启动参数”里点击游戏版本也可安装最新正式版。下载期间保持窗口开启。安装中断可重试同一版本。启动器不会覆盖已存在且没有中断标记的版本目录。

## 后台任务和页面切换

顶栏的“任务”显示正在运行和排队的任务总数。右侧四条短线表示已占用的并行位置。点击进入任务中心，可筛选进行中和已结束的任务，查看进度、失败原因或取消排队。进度百分比对应正在处理的阶段。已开始的安装不能强制取消。退出启动器后不会保留队列和历史记录。

游戏安装、启动、登录、JDK、Horizon、资源安装和后台查询共用四个并行位置。游戏运行期间占用一个位置，退出游戏后释放。超过四个任务会排队，空位优先分给最早提交且可以执行的任务。写入同一资源目录的任务依次执行，其他目录可以并行。切换页面不会中断安装。打开任务中心后按 Esc 可返回原来的页面，保留尚未提交的表单内容。

主导航按标签顺序左右滑动。设置里的“实例参数”“启动器偏好”和“关于”只向上滑动右侧内容。启动台按左右方向键切换实例，按回车安装或启动。启动按钮旁的“实例目录”和“启动参数”各有独立页面。前者可查看存档、模组、资源包和光影，后者可调整版本、窗口大小、全屏、内存和目录隔离。点击“保存更改”或按 Enter 保存，按 Esc 放弃更改并返回。

首次设置和导入时使用启动器内的文件选择页，支持显示隐藏目录。按 Esc 返回原表单。

## 分配内存

启动台、启动参数页和设置共用内存标尺。下限为 1.0 GB，上限按 Linux 报告的物理内存总量向下取到一位小数。例如，15.48 GiB 对应 15.4 GB。沿用启动器的 GB 标注，1 GB 按 1024 MiB 换算。实际分配时请为系统和其他程序留出空间。

慢拖时滑块在刻度附近减速，整 GB 处的停顿更明显。数字跟随滑块上下滚动，快速反向时保留短暂惯性。松手按指针位置保存到 0.1 GB，滑块回弹不改变分配值。拖动时按 Esc 取消。打开「减少动态效果」可关闭阻尼和滚动。

加减按钮、标尺上的滚轮和标尺获得焦点后的方向键每次调整 0.1 GB。Home / End 直接到两端。旧版整数配置仍可读取，超过本机上限的旧配置在载入时会下调。启动时 Java 最大堆内存按最接近的 MiB 传给 `-Xmx`。

## 资源中心和设置

### Minecraft 下载源

在“设置 → 启动器偏好 → Minecraft 下载源”中选择 **官方源**（默认）或 **BMCLAPI**。选择会自动保存到当前游戏根目录的 `lemon.json`。资源中心、安装确认页和任务中心会显示所选来源。新的下载和查询使用新来源，已排队和正在运行的安装沿用提交任务时的设置。

[BMCLAPI](https://bmclapidoc.bangbang93.com/) 镜像由 bangbang93 提供。选择后，Lemon 优先通过镜像获取 Minecraft 版本清单、客户端、依赖、游戏资源及 Mojang Java 运行时。Fabric、Forge 和 NeoForge 的版本列表与支持的 Maven 文件也可使用镜像。镜像连接失败、清单解析失败或文件哈希不符时，Lemon 会尝试官方源。安装文件保留原始地址，切换下载源无需重装已有实例。

Fabric 的启动配置、Quilt 专用接口、加载器的独立校验文件仍从上游获取。Microsoft 登录、Modrinth、Temurin JDK 和 Horizon 使用各自的服务，下载源设置不影响它们。

### 安装与管理

- **Minecraft** 按 Mojang 版本清单展示正式版和快照。可输入版本号筛选，选择原版、Fabric、Quilt、Forge 或 NeoForge。点击加载器版本可更换兼容构建。NeoForge 优先展示正式构建，预览版保留 alpha 或 beta 标记。选择“创建并安装实例”，确认名称和目录隔离。游戏文件可复用，加载器依赖校验完成后才写入版本配置。完成后加入实例库，并保留原有实例选择。也可以从任务详情进入新实例。
- **Forge 和 NeoForge** 从 [Forge](https://files.minecraftforge.net/net/minecraftforge/forge/) 或 [NeoForged](https://maven.neoforged.net/) 的官方仓库读取 SHA-256，校验安装器后再执行。Lemon 在临时目录运行安装器的客户端模式，保留原有启动器配置和同名游戏文件。使用新版安装器格式，旧版 Forge 从 1.12.2 的 14.23.5.2851 起筛选。NeoForge 1.20.1 单独命名，避免与 Forge 配置冲突。
- **Horizon / Rust** 在“资源中心 → Minecraft”中选择“Horizon / Rust”。Lemon 从 [官方发行页](https://github.com/horizon-rust/horizon/releases) 获取 Linux x86-64 启动器，校验 SHA-256 后，通过 [Horizon 命令行](https://github.com/horizon-rust/horizon/blob/main/docs/launcher-commands.md) 安装并检查游戏客户端。随后点击“打开 Horizon”，在 Horizon 中登录 Microsoft、准备资源和游玩。已有 Horizon 版本时只下载新版本，保留原来的实例选择。Lemon 托管的启动器位于 `$XDG_DATA_HOME/cocktail-lemon/horizon`，默认在 `~/.local/share` 下。游戏和存档由 Horizon 管理。实例库提供独立入口，Java 版模组、内存和离线会话不会转给 Horizon。
- **Modrinth** 选定目标实例后搜索模组、资源包、光影、数据包或整合包。模组按游戏版本和加载器匹配，原版可安装资源包。点击“查看安装清单”会优先选择兼容的正式版，解析必要依赖。请核对清单再安装。下载文件会经过 SHA-512 和归档检查，同名但内容不同的文件会保留，已停用资源不会自动重新启用。安装完成后可通过任务详情进入该实例的本地资源。
- **整合包** 在 Modrinth 中按当前实例的 Minecraft 版本搜索。确认后根据 `.mrpack` 清单安装游戏和指定加载器，在实例库创建独立实例，保留原实例。仅支持格式版本 1、Modrinth CDN 上的必需客户端文件，跳过可选文件和服务端文件。先应用 `overrides`，再应用 `client-overrides`。单文件下载上限 1 GiB，整合包内容合计上限 8 GiB。只安装可信的整合包。
- **数据包** 选择目标存档，将 ZIP 放入 `saves/<存档>/datapacks`。存档必须已有 `level.dat`。请在游戏关闭时安装，重新进入世界检查是否启用。
- **Java / JDK** 安装适用于 Linux x64 或 ARM64 的 Eclipse Temurin JDK 8、16、17、21 或 25。下载自 Adoptium，校验 SHA-256 后解压到游戏目录下的 `runtime/temurin-版本`（ARM64 目录追加 `-aarch64`），不修改系统配置。可以为实例指定已安装的兼容版本或恢复自动匹配。启动时优先使用 `--java`，其次是实例指定的 JDK、匹配的托管 JDK、游戏自带运行环境、系统 Java。
- **本地资源** 管理当前实例目录中的文件。

资源中心在后台读取当前游戏目录中的 `mods/*.jar`、`resourcepacks/*.zip`、`shaderpacks/*.zip` 以及带 `.disabled` 后缀的文件。按 `/` 搜索名称、文件名或类别，支持按启用状态筛选和滚轮翻页。每页显示六项。单击一行可查看详情，按 Ctrl+R 重新扫描。资源名称和版本优先读取 Fabric、Quilt、Forge 和 NeoForge 元数据，资源包说明来自 `pack.mcmeta` 或内置的中文介绍，缺失时使用文件名。版本和加载器栏显示当前实例的配置，不代表兼容性检测结果。

“添加资源”支持选择、拖入或粘贴本机文件路径。确认后复制文件，保留源文件，不覆盖同名文件。请只添加可信的模组，并自行确认依赖和版本。原版实例仅支持添加资源包。开关会添加或去掉文件名中的 `.disabled` 后缀，共享目录的其他实例也会受影响。资源包和光影还需要在游戏内选择。移除前会提示确认，文件会移到当前游戏目录的 `.lemon-removed/对应分类目录/`，需要恢复时可手动移回原处。

### 模组依赖与高级启动

在“本地资源 → 模组 → 依赖拓扑”查看必需关系。箭头从模组指向前置，同一模组的多个前置共享起点。图中会标记缺失、停用、重复提供与循环依赖。分析读取 Fabric、Quilt、Forge、NeoForge 的常用声明以及 Fabric 的一层内嵌模组。版本范围仅供核对，复杂条件和未识别的声明可能遗漏。

点击“从 Modrinth 补齐依赖”会提交已启用 JAR 的 SHA-1 摘要，按匹配的项目版本递归查找必需依赖。核对清单后一次安装。此功能依赖 Modrinth 收录的版本和依赖信息，未收录的本地模组需要手动处理。

“设置 → 高级启动 → 常用”可以配置初始堆内存（最大堆的一半）、G1、字符串去重、并行引用处理、上次日志备份和启动前模组检查。默认全部关闭，字符串去重会启用 G1。开启模组检查后，每次启动都会读取本地模组，在必需前置缺失或停用时停止启动。可用 `cargo test --locked launch_preparation -- --ignored --nocapture` 测量模拟版本的 Java 命令准备时间，不包含 JVM 和游戏加载。

高级启动由「常用」和下方四个分页组成，共 36 项。点击横向标签、按左右键或横向滑动来切换页面。打开「减少动态效果」可关闭滑动动画。

- **全局默认**在「设置 → 高级启动」中自动保存。没有单独设置的实例和未指定实例的命令行启动使用这些值。恢复默认只会清除全局设置。
- **单个实例**从启动台的启动按钮旁点击设置图标，切换「实例配置 / 高级启动」。可跨标签编辑，最后点击「保存更改」一起提交。取消会放弃本次修改。
- 带重置图标的行使用实例自己的值，点击图标可恢复跟随全局。「全部跟随全局」清除该实例的高级启动覆盖，保留实验功能。在实例里明确关闭开关或清空文本后保存，可停用相应的全局值。
- 旧版实例已填写的值和启用的开关会保留。旧配置无法区分默认关闭和手动关闭，这些关闭项初次跟随全局。

| 分页 | 可配置内容 |
| --- | --- |
| Java | 自定义 Java 可执行文件、自动内存、初始堆 MiB、元空间上限 MiB、暂停 JVM 优化、附加 JVM 参数、检查 Java 主版本 |
| 游戏 | 窗口宽、高、沿用游戏窗口、直达单人世界、直连服务器、进入 Realms、附加游戏参数 |
| 原生库 | 原生库目录、系统 GLFW、系统 OpenAL、独显优先、Mesa OpenGL 驱动、Mesa Vulkan 设备、环境变量 |
| 进程 | 启动包装器、启动前命令、退出后命令、降低进程优先级、客户端 JAR 校验、Log4j 2 调试输出、GC 日志、CPU 亲和性 |

自动内存使用物理内存的一半，最多 8 GiB。手动调整标尺会关闭自动模式。显式指定的初始堆优先于 50% 预留。命令行使用 `--instance` 时读取实例配置，`--java` 和 `--memory` 优先。直达选项适用于支持 Quick Play 的客户端，保存一个目标会清除另外两个。系统库及显卡选择需要对应的 Linux 驱动和库支持。

命令与参数以空格分隔，带空格的值请加引号。环境变量可写成 `LANG=C.UTF-8 TEST_NAME="My Pack"`。启动包装器会收到 Java 路径和完整游戏参数，可能包含登录令牌。只使用可信程序。启动前和退出后命令在游戏目录中同步执行，不自动调用 Shell。启动前命令失败时取消启动，游戏异常退出后仍执行退出命令。这四个分页不会随实例配置导出。不要将密钥写入配置或共享本地配置文件。

自定义 Java、附加 JVM 参数、环境变量、包装器和进程优先级会暂停快照和预热。直达目标、附加游戏参数和启动前后命令也会暂停主菜单预热。

### 限制游戏使用的 CPU（Linux）

在「设置 → 高级启动 → 进程 → CPU 亲和性」中查看当前允许的逻辑 CPU 编号和绑定预览。留空使用系统默认范围。保存后在下次启动生效，已经预热的游戏需要先退出。也可以用 `lemon --play <版本 ID> --cpu 2` 临时指定，不修改已保存的设置。

| 输入 | 生效范围 |
| --- | --- |
| `2` | 只允许逻辑 CPU 2，所有 JVM 线程在这一个硬件线程上分时运行 |
| `core:2` | 逻辑 CPU 2 所在物理核心的可用硬件线程，可能包含 SMT 同级线程 |
| `0,2-3` | 只允许逻辑 CPU 0、2、3，允许在这三个 CPU 间调度 |

Lemon 在执行 Java 或包装器之前调用 Linux 的 [sched_setaffinity](https://man7.org/linux/man-pages/man2/sched_setaffinity.2.html)。[新线程继承创建者的亲和性](https://man7.org/linux/man-pages/man3/pthread_create.3.html)。CRaC 创建与恢复使用同一范围，在交接游戏参数前检查恢复后的线程。显式指定不可用的 CPU 会报错。启动器以及启动前后命令保持原有调度范围。

绑定不会独占 CPU，也不阻止其他程序或原生库主动修改亲和性。限制到单个逻辑 CPU 会让渲染、模组加载和垃圾回收竞争同一个硬件线程，可能增加启动耗时。

### JVM 类快照（实验性）

在“启动台 → 启动参数 → 高级启动”中为当前实例开启“JVM 类快照”，或在命令行 `--play` 时加上 `--snapshot`。默认关闭。适用于支持 AppCDS 的 HotSpot Java 17 及以上版本。

1. 第一次启动记录 JVM 加载的类。正常退出后，Lemon 另外启动一个不带游戏参数的 JVM 生成并验证快照，任务中心会显示结果。此步骤会增加首次退出后的等待时间。
2. 再次启动时，JVM 尝试映射可共享的类。游戏仍会重新验证会话并初始化窗口、图形、网络和世界。快照不含运行中的游戏进程内存，也不能用来恢复存档进度。已签名的 Minecraft 客户端类和部分自定义加载器的类无法共享，实际收益取决于实例。
3. Java、类路径、启用的模组或高级启动参数变化时会重新学习。游戏异常退出不发布快照。缓存目录不可用或已锁定时沿用普通启动。共享游戏目录的实例共用一个快照位置，切换版本可能触发重建。
4. 快照位于游戏根目录下的 `.lemon-snapshots`，关闭选项即可停止使用。退出游戏和启动器后可删除该目录释放空间。

设置页可切换实例、修改内存、选择窗口尺寸、切换全屏和导出配置。退出全屏时恢复上次选的窗口尺寸。偏好页可调整记忆上次实例、默认视图和排序。减少动态效果会关闭窗口按钮动画、页面切换动效和列表的悬停高亮。更改自动保存到 `lemon.json`，恢复默认前会提示确认。

## 实例配置与存档

默认目录为 `~/.lemon/minecraft`。`--dir` 可以指定独立的启动目录。选择其他游戏根目录后，启动目录下的 `.lemon-location.json` 记录此次选择。实例配置写入所选游戏根目录的 `lemon.json`。切换根目录不会迁移文件。以下 ID 仅用于兼容旧版三实例配置。

| 卡片 | 命令行实例 ID | 开启隔离后的游戏目录 |
| --- | --- | --- |
| 高山生存 | alpine | `instances/alpine/.minecraft` |
| 樱庭物语 | sakura | `instances/sakura/.minecraft` |
| 机械工坊 | factory | `instances/factory/.minecraft` |

发现的本地版本默认共用游戏根目录。若版本目录下已有存档、模组或 options.txt，则沿用该目录。新建实例采用向导设置，复制和导入默认隔离。新实例的命令行 ID 为 `profile-编号`，例如 `profile-4`。移除实例只移除配置，编号不会重用。切换目录不会移动存档。开启隔离后，存档、模组、资源包、光影和 `lemon.log` 随实例分开，版本文件、依赖、游戏资源和 Java 运行时继续共用。每次启动重写当前游戏目录的 `lemon.log`。同一实例更换版本时仍会使用该实例的目录，请在降级前备份存档。仅加载可信来源的版本，版本元数据决定 Java 将执行的代码。

“导出配置”在根目录下的 `exports/` 中写入 JSON 文件。导入支持选择文件、拖放或粘贴路径，文件上限为 1 MB。配置仅转移名称、版本、内存和窗口大小。同名实例自动添加副本后缀。需要单独准备加载器、模组和存档。

## 游戏账户

**中国大陆本地账户** 点击右上角“登录”，输入 3–16 位英文字母、数字或下划线组成的昵称，选择“本地账户”。也可以在启动已安装实例时选择“本地启动”。公网出口 IP 的地区码为 `CN` 时可直接使用昵称，无需先登录 Microsoft。相同昵称对应固定的本地 UUID，大小写不同会改变 UUID。本地身份与 Microsoft 账户的玩家数据可能不同，无法进入要求正版验证的服务器或使用 Realms。

选择本地账户时，Lemon 会向 [Country.is](https://country.is/) 发起 HTTPS 请求。服务不可用或响应无效时尝试 [Cloudflare Trace](https://developers.cloudflare.com/fundamentals/reference/cdn-cgi-endpoint/)。服务会看到本次请求的出口 IP，Lemon 不发送玩家名、凭据或实例信息，也不保存 IP。结果在进程内有效 30 秒，过期后启动时重新检测，排队期间过期也会重查。代理会影响检测结果。港澳台、其他地区及地区无法确认时可使用 Microsoft 登录或恢复已验证会话。系统语言和时区不参与判断。

在使用 systemd-resolved 的 Linux 上，可在 `~/.lemon/local-interface` 写入单个网卡名（例如 `wlan0`），让本地账户地区检测使用该网卡的 DNS 和 IPv4 直连。需要系统提供 resolvectl、timeout 和 curl。指定网卡不可用时检测失败，移除该文件即可恢复默认网络。此设置只影响地区检测。

**Microsoft 个人账户** 点击右上角“登录 → Microsoft 登录”，在系统浏览器中完成授权。桌面端使用授权码和 PKCE，临时监听本机回环端口。通过 Xbox Live 和 XSTS 换取 Minecraft 会话后检查游戏授权和 Java 版玩家资料。启动器使用返回的玩家名、UUID 和访问令牌。默认只在本次运行中保留登录状态。请只安装可信的 Java、实例和模组，运行中的游戏会收到会话信息。

**恢复已验证会话** 首次通过正版验证后，在右上角的游戏账户面板开启“允许离线登录”。关闭 Lemon 后再次打开，点击“登录 → 恢复已验证会话”即可使用仍有效的会话，无需打开浏览器。只适用于已在本机安装完整的 Java 版游戏。系统内核密钥环保存一个账户的游戏会话，不保存 Microsoft 刷新令牌，不写入实例或导出文件。密钥有效期取决于登录服务返回的期限，最长 24 小时，最后两分钟不可再启动。切换账户、退出登录、关闭该选项或重启系统后需要重新联网验证。

未登录时可以管理本地文件和安装实例。Microsoft 登录失败不会自动切换为本地账户。本地账户不会读取密钥环中的已验证会话，也不向 Java 传入 Microsoft 应用 ID、Xbox 身份或访问令牌。

**发布注意事项** 此前的 Minecraft AppID 申请说明所有游戏启动都要求验证所有权。本地账户改变了该行为。发布前应向 Mojang 核对新模式与原申请的差异。此处的本地账户功能并未获得单独的审核确认。


## 命令行

```bash
cargo run -- --install 1.21.1
cargo run -- --install 1.21.1 --source bmclapi
cargo run -- --list
cargo run -- --profiles
cargo run -- --instance profile-4 --play 1.21.1
cargo run -- --play 1.21.1 --memory 4.5
cargo run -- --play 1.21.1 --offline
cargo run -- --play 1.21.1 --local --name LemonPlayer
cargo run -- --dir "$HOME/.minecraft" --java /usr/bin/java
```

命令行默认使用 Microsoft 登录。`--local` 选择联网检测地区的本地账户，昵称优先使用 `--name`，其次使用已保存昵称，默认值为 `Player`。`--offline` 只恢复已验证的会话，不联网检测地区。两个参数不能同时使用，单独提供 `--name` 不会切换账户类型。

直接执行 `target/debug/lemon` 也可以启动窗口。命令行 `--play` 不指定实例时使用共享目录，指定 `--instance` 时读取该卡片的目录模式和内存，显式 `--memory` 优先。可用 `--font` 指定中文字体文件。命令行安装也支持 `--install latest`，默认沿用已保存的下载源。`--source official` 或 `--source bmclapi` 只对本次安装生效。版本目录名需与 JSON 的 id 匹配。

继承式版本可以使用父版本的 JAR。启动时按加载器优先的顺序去除重复的 JAR 路径，Forge 和 NeoForge 的忽略列表使用实际客户端 JAR 文件名。启动失败时查看游戏目录中的 `lemon.log` 和终端输出。

## 验证

先运行 `./build.sh` 构建本地 Tessel 及前端动态库。测试需要支持 Java 源文件模式的 JDK 11+，只使用临时目录、测试文件和本地 Java 进程。

```bash
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
```

运行 `cargo test --locked live_bmclapi -- --ignored --nocapture` 可联网核对镜像清单、1.21.1 版本文件与加载器版本查询。

原版下载使用 Mojang 版本清单，按 SHA-1 校验客户端、依赖、资源和运行时。安装中断后再次安装同一版本，会复用校验通过的文件。需要联网验证加载器、Modrinth 和 JDK 安装时运行 `cargo test --locked live_ -- --ignored --nocapture`。这些测试使用临时目录，会下载真实的加载器依赖、模组、Horizon 启动器与客户端和完整 JDK 17，不登录玩家账户。

以下命令分别使用临时密钥和已有的原版游戏副本验证离线会话与官方安装器。Forge 测试在临时目录运行，检查安装结果与启动参数，不会启动游戏。

```bash
cargo test --locked keyring_roundtrip -- --ignored
LEMON_TEST_MC="$HOME/.lemon/minecraft" LEMON_TEST_VERSION=1.20.1 cargo test --locked live_forge -- --ignored --nocapture
```

### Lemon Bridge 与 CRaC 实验

仅支持 Linux 下使用 Java 21 或 25 的 Fabric、NeoForge 实例。选择实例后，打开「设置 → 实验功能」，下载对应的 Zulu CRaC JDK，开启「CRaC 进程快照」。内置下载面向 x86_64 和 aarch64 的 glibc 环境，独立于常规 Java。也可以将 `LEMON_CRAC_HOME` 指向带 Warp 和 javac 的匹配 JDK 目录。命令行可用 `lemon --play <版本 ID> --crac`。默认关闭，与「JVM 类快照」AppCDS 互斥。

首次启动需要编译 Bridge、创建并恢复 C1，可能更慢。Bridge 只预加载部分加载器类，等待工作线程结束，检查原生库映射后生成检查点。恢复回调完成后，Rust 再次检查当前会话的本地有效期，通过管道发送本次游戏参数和登录令牌。加载器主入口、模组初始化、图形和音频初始化、世界及配置访问都留在恢复之后。这里没有联网重新认证、保存游戏进度或重建已有原生句柄。实际加速效果需按实例测量。

检查点保存在游戏根目录的 `.lemon-crac`，会根据实例目录、Java、类路径、模组、JVM 参数和 Bridge 的变化重新生成。关闭游戏和启动器后可删除此目录。请勿分享或导入他人的进程镜像。准备或恢复失败时，Lemon 会尝试常规启动。交接成功后若游戏崩溃，不会重复启动。

#### 后台预热主菜单

在「设置 → 实验功能」中安装对应 JDK，打开「后台预热主菜单」。开关会同时启用 CRaC。先在账户面板登录或恢复有效会话，再回到当前实例首页。Lemon 会自动启动一次游戏。直接点击「启动游戏」后才登录会按常规流程进入游戏。后台启动失败时不会另外启动一个客户端。

- 「主菜单预热中」时可以点「显示游戏」提前查看同一个窗口。早期加载窗口可能短暂出现。
- 「主菜单已就绪」表示 Bridge 在游戏线程连续三次检测到标准标题界面，且没有加载遮罩。点击「进入游戏」唤回驻留的 GLFW 或 SDL 窗口。自定义主菜单、首次设置和错误提示可能使窗口提前显示。
- 预热会运行模组，持续占用内存、显存和部分 CPU，也可能播放菜单音乐。关闭预热或退出 Lemon 会让后台窗口重新显示。最多等待约 5 分钟识别菜单，预热约 15 分钟后自动显示。游戏进程退出后需重新加载。

#### 磁盘检查点和时序诊断

「C2 / C3 时序诊断」随 CRaC 恢复生效。在实例目录的 `lemon.log` 中搜索 `[Lemon Bridge]`，可查看恢复后观察到的原生库映射、模组初始化、渲染线程提交画面及标准主菜单就绪的时间。模组初始化记录中的 `nativeMapped=true` 表示当时已映射相关原生库。采样可能错过短调用，也无法证明所有模组初始化完成或主菜单可用。NeoForge 的早期窗口可能在模组构造前启用图形资源，因此暂不创建 C2 或主菜单 C3 检查点。

### CRaC 验证

以下测试分别验证模拟加载器的参数交接、预热与窗口唤回，以及已安装实例的 C1 创建与重复恢复。后者停在调用真实加载器主入口之前。请替换本地路径和版本 ID，并选择与实例匹配的 JDK。

```sh
export LEMON_CRAC_HOME=/path/to/zulu-crac-jdk21
cargo test --locked crac_launch_handoff -- --ignored --nocapture
LEMON_TEST_MC="$HOME/.lemon/minecraft" LEMON_TEST_VERSION=neoforge-21.1.269 \
cargo test --locked crac_loader_bridge -- --ignored --nocapture
```

**原版类加载对照实验** 使用支持 Warp 的 Zulu CRaC JDK 和已安装的原版客户端。以下测试只在临时目录创建进程检查点，不修改游戏目录，不读取登录会话，不调用游戏入口。

```sh
LEMON_CRAC_HOME=/path/to/zulu-crac-jdk21 \
LEMON_TEST_MC="$HOME/.lemon/minecraft" LEMON_TEST_VERSION=1.21.1 \
cargo test --locked crac_client_probe -- --ignored --nocapture
```

测试复用 Lemon 的类路径解析逻辑，加载客户端入口及 2,000 个类，不执行类初始化。每次恢复都会验证内存标记、类对象、当前轮次参数和客户端 JAR 读取。两种模式交替执行，跳过首轮预热后各计时五次，计时包括启动进程、检查和退出。结果只衡量该实验工作负载，不代表进入游戏主菜单的时间。检查点随测试临时目录删除。启动器的“JVM 类快照”仍使用 AppCDS。

### 交互延迟复测

构建后运行 `./tests/latency.sh`。用 `LEMON_BIN=target/release/lemon ./tests/latency.sh` 测量 Release 版，脚本同时记录交互前后的 RSS、PSS 和匿名内存（单位 KiB）。`./tests/window.sh` 也支持 `LEMON_BIN`。需要 Xvfb、xauth、X11 开发头文件、libXtst 和可用于虚拟桌面的 Vulkan 驱动。脚本先验证内存标尺的阻尼、快速反向和边界，再在独立的 1280 × 800 虚拟桌面和临时游戏目录中运行启动器，输出从点击到目标区域像素变化的毫秒数。切页后等待 400 毫秒再测下一次点击，避免把上一页的动画计入新一轮。每组操作重复三轮，`after-motion` 表示连续移动鼠标 100 次后打开设置。对比修改前后结果时请保持驱动、窗口尺寸和构建模式一致。


### 窗口操作验证

构建后运行 `./tests/window.sh`。该测试另需 IceWM，在独立的 Xvfb 会话中验证 X11 窗口标识和图标、下载源切换和持久化、开源许可分页、快速反向切页、任务中心返回、设置子页、实例目录和启动参数，以及窗口装饰、最大化与还原、最小化、双击顶栏、拖动、缩放、取消关闭和正常退出。测试使用独立的临时目录。

运行 `./tests/desktop.sh` 验证桌面入口和图标安装，并模拟 Wayland 无法连接时自动回退到 X11。该测试需要 Xvfb、xauth、xprop 和 desktop-file-validate，使用临时应用菜单。
