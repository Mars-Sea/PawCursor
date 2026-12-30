# PawCursor（爪爪光标）

> [!IMPORTANT]
> **致谢与声明**：本项目的核心创意、小猫外观风格与交互动作灵感均源自原作者的作品 **[www.catcursor.space](https://www.catcursor.space)**，在此向原作者致以诚挚感谢！
>
> 本仓库仅为重新实现的个人原型项目。如果你喜欢这只小猫，**强烈建议前往 [www.catcursor.space](https://www.catcursor.space) 付费支持原作者**，鼓励优秀的原创设计与开发。

一只代替鼠标箭头的小猫，支持 macOS、Windows 10/11 和 Linux（X11 / Xorg）。目前是原型。

- 内置黑猫和橘猫，大小可调；也可以安装自己做的宠物（见下）。
- 只代替箭头。文本、手形、缩放等光标保持系统原样。
- 小圆点标出准确的点击位置，猫站在它旁边，不会挡住它。
- 退出或崩溃后，系统箭头会自动恢复。

## 动作

| 你做的事 | 猫的反应 |
|---|---|
| 启动软件 | 宠物以 3.8× 超大特写从屏幕底边探头眨眼，跃上桌面并背身漫步走入屏幕中央（透视渐远缩小并留下消散肉垫脚印），在中央回眸轻叫后小跑贴近光标就位（点击可随时提前结束，可在托盘开关「启动入场动画」） |
| 移动鼠标 | 先看向目标，再转身跟上。快移时跑，停稳后回头看你 |
| 左键、右键 | 伸左爪、右爪，支持连拍。macOS 上按住 Control 单击也算右键 |
| 中键 | 两只爪子一起拍 |
| 按住左键拖动 | 伸爪，松开时收爪。可选抓住毛线球，松手后球落地弹跳 |
| 滚轮 | 团成球打滚 |
| 轻轻摇晃鼠标 | 呼噜，冒爱心 |
| 用力摇晃鼠标 | 转晕摔倒 |
| 调音量 | 调高时大声张嘴，调低时轻声叫，静音时保留画面。连续调节会延长动作 |
| 等待加载 | 坐下，额头上转圈。Windows 与 Linux 看忙碌光标，macOS 看正在启动的应用 |
| 移入弹出菜单 | 右键菜单、二级子菜单或菜单栏下拉菜单内自动平滑缩小并贴近小圆点，移出或关闭菜单后恢复原大小 |
| 进入全屏应用 | 看电影、打游戏或进入全屏空间时自动隐藏宠物、停止音效并恢复系统箭头，退出全屏后自动恢复（可在托盘关闭「全屏时自动隐藏」） |
| 不动 6、13、40 秒 | 坐下、趴下、睡觉 |
| 坐着待一会儿 | 偶尔侧过身伸个懒腰 |
| 选择「回窝休息」 | 跑到屏幕角落的窝里睡觉。点击、拖动和滚动都不会唤醒。再次左右快滑（需开启手势）或在菜单中取消「回窝休息」即可唤醒 |

托盘中的「动作音效」「互动毛线球」「左右快滑回窝」默认关闭，「全屏时自动隐藏」默认开启，选择会保存。托盘还支持一键切换「开机自启动」（macOS 写入 LaunchAgent、Windows 写入当前用户启动项、Linux 写入 XDG Autostart，移动程序位置后自动同步路径）以及「检查更新」（启动后后台静默检查 GitHub Releases，发现新版本后支持校验 SHA-256 一键更新重启或打开下载页）。开启快滑回窝后，连续快速水平甩动可切换休息状态，关闭时水平甩动也能逗猫。拖动期间暂停识别摇晃手势。

macOS、Windows 和 Linux（PipeWire / PulseAudio）会读取默认输出设备的音量和静音状态，系统滑块调节也能触发。能读到音量时显示音量条。部分 HDMI 等设备没有软件音量控制，在系统能送达媒体键事件时只提示按键，收不到事件时无法显示变化。程序不会改动系统音量。音效包括猫叫、拍爪、翻滚、摔倒、呼噜和打盹。

每个关节都挂在一根弹簧上，姿势之间是弹过去的，不是切换的。走路和奔跑是真实的步态，脚下有各自的影子。

可以为每只宠物设计点击、连点、拖动、滚动、加载、音量、休息和回窝时的反应。骨骼包用 `[[actions]]` 编排动作和附件，用 `[responses]` 继承、替换、叠加或关闭事件表现，还能调整跟随距离、步态、小习惯，以及定制窝、道具、特效和内置音效。旧版 `format = 1` 骨骼包无需迁移。

屏幕四周也归每只宠物自己发挥：爬墙、倒爬、黏附、悬停或者不离地，再加上各自在墙边、屏幕顶端和底边的动作（`wall_idle`、`ceiling_idle`、`floor_idle` 等）。比如黑猫会从顶边倒垂下来，柴犬会扒着墙站起来张望，史莱姆会滴成长长一滴再弹回去。

## 宠物

宠物是一个只含纯数据 `pet.toml` 的文件夹，没有代码。统一采用 **2.5D 程序化 SDF 骨骼动画引擎**（240Hz 关节弹簧 + 数据驱动 12 组 SDF 着色器），支持多种骨骼形态：

- **`quadruped`（四足，`format = 1` 或 `2`）**：猫、狗、狐狸、兔子等四足动物。内置黑猫和橘猫也是这种格式。
- **`biped`（双足，`format = 2`）**：企鹅、小恐龙、Q 版角色等直立形态，带双足步态与双臂/双鳍交互。
- **`avian`（羽翼，`format = 2`）**：小鸟、猫头鹰、小龙等飞行形态，带 3D 振翅、动态喙与扇形尾羽，快移时展翅飞翔。
- **`blob`（软体，`format = 2`）**：史莱姆、团子、幽灵等零腿软体，带强弹性挤压拉伸弹跳与惯性晃动。

参见[制作说明](skills/cat-cursor-pet/SKILL.md)。

装好的宠物放在：

- macOS：`~/Library/Application Support/Cat Cursor/pets/`
- Windows：`%APPDATA%\Cat Cursor\pets\`
- Linux：`~/.local/share/pawcursor/pets/`（遵循 `$XDG_DATA_HOME`）

每个子文件夹的名字就是宠物 id（小写英文和连字符，例如 `red-panda`），新建、修改或删除文件夹后，正在运行的程序一秒内就会认出来。有问题的宠物在菜单里显示为「id（格式有误）」且不能选；正在用的宠物被改坏时，会继续用上一个能读的版本。程序启动时如果设置里的宠物不见了，会退回黑猫。

托盘图标的「宠物」菜单里可以切换宠物、打开宠物文件夹、复制 AI 提示词、导出 AI 技能。

`examples/pets/` 有多只不同骨骼形态的示例宠物：`shiba`（柴犬）、`rabbit`（小白兔）、`lihua-classic`（经典棕狸）、`lihua-socks`（白手套狸花）、`lihua-silver`（冷调银狸），以及 `format = 2` 多形态示例 `penguin`（双足小企鹅）、`bluebird`（羽翼小蓝鸟）和 `slime`（软体果冻史莱姆）。试一下：

```sh
./target/release/cat-cursor --check examples/pets/shiba
./target/release/cat-cursor --simulate examples/pets/shiba idle
./target/release/cat-cursor --preview examples/pets/shiba target/shiba.png
./target/release/cat-cursor --install examples/pets/shiba
```

完整的格式文档见 `skills/cat-cursor-pet/SKILL.md`：每个字段的范围、坐标系、通道正方向、关键帧写法、动作配方、精灵图规格和预览检查清单都在里面。它同时也是下面给 AI 用的提示词。

## 用 AI 做宠物

程序里带一份完整的提示词。它教 AI 先问清想要什么，再写宠物、照设计图量比例、跑检查、生成并排对比图并自己看图修改，最后安装；没有命令权限时也能只输出一份完整的 `pet.toml` 让用户手动放进去。

三种用法：

1. **粘贴到任意 AI 对话**：托盘图标 → 宠物 → 复制 AI 提示词，粘贴进去，再说想要什么宠物、什么颜色、点击和抚摸时各做什么动作。
2. **装成 AI 技能**：托盘图标 → 宠物 → 导出 AI 技能，会把 `SKILL.md` 写到 `~/Library/Application Support/Cat Cursor/skill/cat-cursor-pet/`（Windows 为 `%APPDATA%\Cat Cursor\skill\cat-cursor-pet\`，Linux 为 `~/.local/share/pawcursor/skill/cat-cursor-pet/`）并打开上一层 `skill` 文件夹，把它复制或链接到代理的技能目录即可；也可以直接安装到指定目录：

   ```sh
   ./target/release/cat-cursor --install-skill ~/.claude/skills
   ./target/release/cat-cursor --install-skill ~/.codex/skills
   ```

   导出的技能里写好了本机程序的路径，AI 可以直接调用 `--check`、`--preview`、`--install`，看着预览图迭代。程序移动位置后重新导出一次即可。
3. **打印全文**：`./target/release/cat-cursor --skill > prompt.md`。

## 命令行

托盘图标里可以换宠物、调大小、隐藏小猫、回窝休息、切换模式或退出。`Ctrl+Alt+C`（macOS 是 `⌃⌥C`）显示或隐藏小猫。

在菜单里选的设置会保存到 `%APPDATA%\Cat Cursor\settings.txt`（macOS 为 `~/Library/Application Support/Cat Cursor/settings.txt`，Linux 为 `~/.local/share/pawcursor/settings.txt`）。命令行选项只影响这一次运行：

| 选项 | 作用 |
|---|---|
| `--size N` | 大小，百分比，40 到 300 |
| `--cat PET` | 用哪只宠物：`black`、`orange` 或已安装宠物的 id |
| `--follow` | 保留箭头，猫跟在后面 |
| `--demo` | 猫跟随模拟的指针，不影响真实光标，退出时报告帧间隔 |
| `--seconds N` | N 秒后自动退出 |

下面这些不显示宠物，做完就退出。`PET` 可以是内置或已安装宠物的 id，也可以是文件夹路径：

| 选项 | 作用 |
|---|---|
| `--pets` | 列出内置和已安装的宠物，坏掉的会标出来 |
| `--simulate PET SCENARIO` | 用模拟输入查看触发和播放时间线，可选 `idle`、`sleep-cycle`、`rapid-click`、`drag`、`nest`、`edges`、`interactions`，最长 180 秒 |
| `--check PET` | 检查宠物；写错的字段名、颜色格式或 TOML 语法直接指出位置，其余取值问题一次列全 |
| `--preview PET OUT.png [ACTION]` | 把宠物画成一张总览图（含专属窝），单独看窝（传 `nest`）、看它在屏幕四边的样子（传 `edges`）、预览音量反馈（传 `volume`，宠物自定义动作优先），或看某个动作的过程（触发名，或它在文件里的序号，从 1 数起） |
| `--compare PET DESIGN.png OUT.png` | 把设计图和宠物的正面、坐、站、侧面、跑步画在一张图里，末行是桌面上的真实大小，方便对照修改。设计图要 PNG |
| `--install PET` | 检查后复制到 pets 文件夹，已有同名宠物则更新 |
| `--install-skill FOLDER` | 把 AI 技能写到 `FOLDER/cat-cursor-pet/SKILL.md` |
| `--skill` | 打印 AI 提示词/技能全文 |
| `--help`、`--version` | 用法和版本 |

## 代码结构

| 文件 | 内容 |
|---|---|
| `src/cat.rs` | 行为：跟随、休息、反应和宠物自定义动作的调度，与系统无关 |
| `src/cat/motion.rs`、`src/cat/yarn.rs` | 转向、追赶、步态切换和毛线球运动 |
| `src/volume.rs`、`src/sound.rs` | 音量事件和可选音效，使用 Sound 生成并剪辑的音效位于 `assets/audio/` |
| `src/pose.rs`、`src/morphology.rs` | 通用 3D 骨骼、240Hz 关节弹簧，以及多形态驱动器（`quadruped` / `biped` / `avian` / `blob`） |
| `src/pet.rs` | 宠物文件格式（`pet.toml` v1/v2）、校验和打开 |
| `src/figure.rs`、`src/figure/morphologies.rs`、`src/figure.wgsl` | 数据驱动的 12 组 2.5D SDF 渲染管线：把不同形态的骨骼画成贴纸风格宠物 |
| `src/preview.rs` | 把宠物画成多姿势预览图，供 `--preview` 和示例工具共用 |
| `src/render.rs` | 用 wgpu 绘制（Metal、Direct3D 12、Vulkan / OpenGL ES） |
| `src/platform/` | 各系统的窗口、鼠标、光标、打开文件夹和剪贴板 |
| `src/app.rs`、`src/tray.rs`、`src/settings.rs`、`src/intro.rs`、`src/update.rs` | 主循环、托盘和快捷键、设置、开启动画、软件更新 |
| `src/pets.rs`、`src/skill.rs`、`src/cli.rs` | 宠物库和热更新、内嵌的 AI 技能、命令行工具 |
| `skills/cat-cursor-pet/SKILL.md` | 给 AI 的提示词/技能，也是宠物格式的完整说明 |
| `pets/black/pet.toml`、`pets/orange/pet.toml` | 内置猫，用和插件完全相同的格式写成 |
| `examples/pets/` | 示例宠物（柴犬、小白兔、经典棕狸、白手套狸花、冷调银狸） |

## 检查与打包

```sh
cargo test
cargo clippy --all-targets
cargo run --example sheet -- target/sheet.png [PET] [first row] [rows] [unit]  # 所有动作逐帧画到一张图里
cargo run --example sheet -- --tray target/tray.png [pets...]                 # 托盘图标
cargo run --example sheet -- --nest target/nest.png [pets...]                 # 各宠物的专属窝与睡姿
cargo run --example sheet -- --nest-styles target/nest_styles.png             # 全部 6 种内置窝样式
./scripts/package.sh                                                          # 同时打包 macOS 和 Windows 到 dist/
```

打包产物位于 `dist/`（GitHub Releases 自动发布全平台构建）：
- `PawCursor-macos-arm64.dmg` / `PawCursor-macos-x86_64.dmg`（macOS 拖放安装映像，内含带图标的 `PawCursor.app`）
- `PawCursor-windows-x86_64.exe` / `PawCursor-windows-arm64.exe`（Windows 独立可执行文件，内置程序图标；本地打包自动优先用 `mingw-w64`，未安装时通过 Docker/OrbStack 容器交叉编译并缓存）
- `PawCursor-linux-x86_64.AppImage` / `PawCursor-linux-arm64.AppImage`（Linux 通用便携 AppImage，`chmod +x` 后即可运行）
- `PawCursor-linux-x86_64.deb` / `PawCursor-linux-arm64.deb`（Ubuntu / Debian 安装包，`sudo apt install ./PawCursor-linux-*.deb`）

### Linux 桌面说明

- **完整支持 X11 / Xorg 会话**（Ubuntu / Debian / Fedora / Arch / Mint / KDE Plasma X11 / XFCE 等）：支持透明置顶穿透覆盖层、XInput2 全局点击与滚轮、XFixes 智能隐藏箭头与忙碌检测、PipeWire / PulseAudio 音量反馈与音效，以及零 GTK 依赖的纯 Rust StatusNotifierItem 系统托盘。
- **Wayland 提示**：Wayland 的安全隔离不允许普通应用全局读取鼠标坐标或隐藏系统光标，若在 Wayland 下通过 XWayland 启动，部分跨窗口交互会受限。建议在登录界面切换为 X11 / Xorg 会话以获得完整体验（`--check`、`--simulate`、`--preview`、`--install` 等命令行工具在任意会话均可使用）。

## Windows 登录时提示「无法验证发布者」

Windows 版是独立的 `.exe`。托盘勾选「开机自启动」后，PawCursor 会在当前用户的启动项中登记这个文件。如果文件带有 Internet 下载标记，Windows 登录时可能仍会等待你确认。开启自启时，PawCursor 会检测该标记并询问是否打开文件属性，不会自动解除锁定。

1. 确认文件来自 [PawCursor 官方发布页](https://github.com/Mars-Sea/PawCursor/releases)，在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 -LiteralPath 'D:\软件\PawCursor-windows-x86_64.exe'`（换成实际路径），与同版本 `SHA256SUMS.txt` 对应文件的值核对。来源不明或校验不符时，请勿运行。
2. 核对无误后，在「打开文件 - 安全警告」中取消勾选「打开此文件前总是询问」，再点「运行」。也可以右键该文件，打开「属性 → 常规」，勾选「解除锁定」并点「应用」。只需处理这个文件。
3. 确认托盘「开机自启动」已勾选，在 Windows「设置 → 应用 → 启动」中确认 PawCursor 已启用，再注销并重新登录验证。手动下载新版替换后，若再次出现提示，请重新核对新文件。

## Windows 验证清单

透明显示和退出后恢复箭头已在 Windows 11 上确认过。下面这些还没有：

1. 弹出通知时，把鼠标移到通知上：箭头恢复，离开后变回小圆点。
2. 通知只盖住猫、没有盖住鼠标时：小圆点仍然可见。
3. 托盘菜单里换大小、换宠物：立即生效，重启后还在；「宠物」菜单里新建的宠物能出现，坏掉的显示「（格式有误）」且不能选。
4. 「打开宠物文件夹」能打开 `%APPDATA%\Cat Cursor\pets`；「复制 AI 提示词」粘贴出来是完整中文提示词；「导出 AI 技能」能打开导出的目录。
5. `cat-cursor.exe --pets`、`--check`、`--preview`、`--install` 在命令行里输出正常（含从资源管理器双击后弹出的控制台窗口）。
6. 精灵图包（如 Codex 宠物）在 Windows 上缩放和帧播放正常。
7. 滚轮、右键、拖动、摇晃和音量键：猫有对应的动作，鼠标不卡顿。
8. 在任务管理器里结束主进程：箭头恢复。如果没有恢复，再启动并正常退出一次即可。
9. 在缩放比例不同的两块屏幕之间移动：猫和小圆点的大小、位置正确。
10. 睡眠唤醒、锁屏和解锁之后：猫仍然正常。
11. 使用带 Internet 下载标记的便携版开启自启，选择「否」后标记保留。关闭再开启自启，选择「是」能打开当前文件的属性。手动解除锁定后再次开启自启不再弹窗，注销再登录能自动启动。

猫不能显示在系统通知上面：Windows 把通知放在普通程序够不到的一层。要做到这一点，程序需要签名、安装到 Program Files，并申请 UIAccess 权限。

## 外观与来源

猫的样子和动作源自原作者 **[www.catcursor.space](https://www.catcursor.space)** 的创意，并同时参考了 [brocketdesign/cat-cursor](https://github.com/brocketdesign/cat-cursor) 的做法重新实现：关节弹簧、挤压拉伸、逐个关键帧设计的动作、边走边追上指针再回头看向用户。代码、颜色、形状都是自己写的，没有复制它们的代码、图片或声音。

两个来源都没有写明许可证。自己用没有问题；公开或商用之前，建议先取得原作者同意，或者把外观换成自己的设计。如果你喜欢这个创意，欢迎前往 [www.catcursor.space](https://www.catcursor.space) 付费支持原作者。

## Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

### Scope of Signed Artifacts
Only official Windows release executables built reproducibly from this repository via GitHub Actions ([`.github/workflows/release.yml`](./.github/workflows/release.yml)) are submitted for code signing.

### Team Roles
- **Authors / Committers & Reviewers**: [@Mars-Sea](https://github.com/Mars-Sea) — responsible for source code maintenance and reviewing all changes and pull requests.
- **Approvers**: [@Mars-Sea](https://github.com/Mars-Sea) — responsible for verifying release builds and explicitly approving code signing requests in SignPath.

### Privacy Policy
This program will not transfer any personal information, cursor coordinates, input events, or telemetry to other networked systems unless specifically requested by the user or the person installing or operating it.

Network activity in the desktop application is strictly limited to:
- A read-only HTTPS GET request to the GitHub Releases API (`https://api.github.com/repos/Mars-Sea/PawCursor/releases/latest`) to check for newer releases (automatically once after interactive launch, or when the user clicks "Check for Updates").
- Downloading official release assets and `SHA256SUMS.txt` from `https://github.com/Mars-Sea/PawCursor/releases` only when explicitly triggered by the user via the update menu item.

No user identifiers, analytics, crash dumps, or usage metrics are ever collected or transmitted.

（中文说明：Windows 官方发行版计划采用 SignPath.io 与 SignPath Foundation 提供的免费开源代码签名服务；仅通过本仓库公开 GitHub Actions 工作流构建的官方产物会提交签名。桌面端完全在本地运行，不收集或上传任何个人数据、鼠标坐标、输入事件或遥测信息，仅在启动后静默或手动点击「检查更新」时请求 GitHub Releases API 获取最新版本号，并在用户主动点击更新时下载官方安装包与校验文件。）

## 许可证

本仓库的原创源代码（桌面端、WASM 引擎与 Web 端）采用 **[GNU Affero General Public License v3.0 (AGPL-3.0-only)](./LICENSE)** 开源发布。

- 修改后对外分发或部署网络服务（包括 Web 端与社区宠物市场服务）时，需遵守 AGPL-3.0 条款公开对应源代码。
- 该许可证仅覆盖本仓库原创代码，不代表对第三方灵感设计或仓库中第三方动漫二创素材（如 `pets/bond-forger/`）授予额外权利。
