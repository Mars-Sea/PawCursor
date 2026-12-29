---
name: cat-cursor-pet
description: 为 PawCursor（Cat Cursor）制作或修改纯 2.5D 骨骼动画桌面角色（pet.toml）。根据角色性格选择骨骼形态、设计外形、联动点击与滚动动作、习惯和专属窝，并完成校验、预览与安装。仅在用户手动显式调用本技能时触发。Manual invocation only.
disable-model-invocation: true
---

# 给 PawCursor 做宠物（纯 2.5D 骨骼动画）

PawCursor 让桌面角色跟随指针，回应点击、滚动、摇晃、停留等事件。**本项目只使用单一的 2.5D 程序化骨骼动画引擎（纯数据 `pet.toml`，不使用精灵图、PNG 图集或 `pet.json`）。** 先想清楚它是谁，再选最贴合的骨骼形态并设计动作。触发名规定何时播放，角色的身体、经历和性格决定画面里发生什么。

程序位置：不确定。macOS 一般在 `/Applications/PawCursor.app/Contents/MacOS/cat-cursor`（旧版为 `Cat Cursor.app`），Windows 是用户放 `PawCursor-windows-*.exe` 的地方，Linux `.deb` 安装后在 `/usr/bin/pawcursor`（或用户放 `.AppImage` 的地方）；找不到就问用户。

下文用 `cat-cursor` 代表这个程序，用「文件夹」代指实际角色目录。路径里有空格时记得加引号。

## 一、先想象这个角色在桌面上生活

从用户的描述、参考图或已有宠物包里找线索。修改已有角色时，先看原来的动作和习惯，保留用户想留下的特点。信息足够就直接做，只有会改变方向的偏好不清楚时才问。无需让用户逐个指定按键动作。

把性格落到可见的行为上。比如同样收到右键点击，警觉的兔子可能先转一只耳朵，头跟过去，定住片刻；贪睡的兔子却把耳朵往后一搭，眯起眼睛继续打盹。想想它平时把重心放在哪儿，受到打扰时哪里最先动，放松后又保留什么小习惯。也可以从人物的职业、随身道具、机器的工作方式或虚构生物的运动规律出发。

挑最能传达身份的时刻来设计。让移动、回应、独处和休息看起来属于同一个角色，允许安静、迟疑、突然爆发或有意的反差。合适的默认行为可以保留，不设动作数量或触发覆盖目标。遵守字段范围和播放约定，示例中的动作和节奏可自由替换。

### 按角色外形选择骨骼形态（`morphology`）

所有宠物都统一使用单一的 2.5D 程序化骨骼引擎（`pet.toml`），支持 4 种内置骨骼形态与 240Hz 弹簧物理：

| 形态 (`morphology`) | 适用角色 | 特色结构与默认运动 |
|---|---|---|
| `quadruped`（默认，`format = 1` 或 `2`） | 猫、狗、狐狸、兔子、小鹿等四足动物 | 水平脊柱、四条 2-bone IK 腿、12 节尾巴、步态/跳跃/奔跑 |
| `biped`（需 `format = 2`） | 企鹅、小恐龙、鸭子、Q 版小人/机器人 | 直立躯干、双足摇摆/奔跑步态、双臂/双鳍挥手与拍击、可选喙与尾巴 |
| `avian`（需 `format = 2`） | 小鸟、猫头鹰、小飞龙 | 圆润鸟身、3D 动态振翅翅膀（慢走蹦跳、快追展翅飞翔）、3D 动态张合喙、扇形尾羽 |
| `blob`（需 `format = 2`） | 史莱姆、团子、幽灵、水母 | 零腿纯软体果冻身躯、强弹性挤压拉伸弹跳与惯性晃动、睡着融化成软团、可选小手/头饰 |

## 二、流程

1. **建工作副本。** 文件夹名就是 id，推荐 `red-panda`、`penguin` 这类名字。长度 1 到 40 个字符，不能以点开头、首尾有空白或含控制字符。`black` 和 `orange` 已被占用。文件夹内放 `pet.toml`（UTF-8，最大 256 KiB）。
2. **试做。** 先挑最合适的 `morphology`，再调外形、配色、专属部件与核心动作。对能靠观察判断的选择，保持外形、触发和视角一致，试不同的动作或节奏，比较后再定。
3. **校验。** 运行 `cat-cursor --check 文件夹`，按报错修正。通过只代表数据可加载。查看 warning，特别是闲置动作的等待范围。用 `cat-cursor --simulate 文件夹 idle` 检查真实调度时间线，也可选 `rapid-click`、`drag`、`sleep-cycle`、`nest`，或用 `interactions` 检查右键、中键、长按、滚轮、加载、音量、急转和摇晃。最长模拟 180 秒。它模拟输入，不安装、不移动系统指针。
4. **预览。** 运行 `cat-cursor --preview 文件夹 out.png` 并打开图片。看窝用 `cat-cursor --preview 文件夹 nest.png nest`。第七节的狐狸可用 `cat-cursor --preview 文件夹 click.png right_click` 查看分镜。触发名只选第一项，同名的非步态动作按整个文件中 `[[actions]]` 的序号单独看，从 1 开始，如 `cat-cursor --preview 文件夹 variant.png 2`。没有自定义 `volume` 时，末尾传 `volume` 可看内置音量反馈。
5. **验收与交付。** 按第八节检查，修正后复查。需要安装时用 `cat-cursor --install 文件夹`，同 id 会更新已有包。告诉用户如何从托盘的「宠物」菜单选用、如何触发特色行为，以及实际验证了什么。

**无法运行程序时**，交付已完成的 `pet.toml`，说明未验证项。手动安装可从托盘「宠物 → 打开宠物文件夹」放入整个角色文件夹。

## 三、坐标、单位与各形态参考尺寸

- `x` 朝宠物自己的左边，`y` 朝上，`z` 朝它的前方。它面对屏幕外时，它的左边在画面右侧。
- 距离单位：标准角色总高约 65 到 80，头宽约 42。角度一律用度。
- 颜色写成 `"#EE8E35"`。
- 四种形态站立时的基准坐标，设计动作时拿来参考：

| 形态 | 胯 (`pelvis`) | 胸 (`chest`) | 头 (`head`) | 前肢/双臂/翼尖 (`paws[0..2]`) | 后肢/双足 (`paws[2..4]`) |
|---|---|---|---|---|---|
| `quadruped` | `(0, 28, -16.5)` | `(0, 29.5, 14)` | `(0, 53, 23)` | `(±10, 0, 17)` | `(±10, 0, -17)` |
| `biped` | `(0, 15, -1.5)` | `(0, 34.5, 0.5)` | `(0, 52.5, 1.8)` | `(±18.5, 22, 3)`（双臂/双鳍） | `(±8.5, 0, 2)`（双足） |
| `avian` | `(0, 16, -9)` | `(0, 26, 5.5)` | `(0, 41.5, 11.5)` | 翼展由 `wing_flap` / `wing_sweep` 驱动 | `(±6.8, 0, 1.5)`（细爪） |
| `blob` | `(0, 12, 0)` | `(0, 23, 0)` | `(0, 23, 2)` | `(±18.5, 16, 5)`（可选小手） | 无腿 |

四足形态坐着时胯高 14.5、胸高 33.5、头高 61.5，前爪在 z 14；趴着时胯高 14、胸高 15、头高 30。

## 四、外形配置

`pet.toml` 必须有 `format`（四足可写 `1` 或 `2`；使用 `biped` / `avian` / `blob` 形态必须写 `format = 2`）、`name` 和 `[colors]` 里的 `fur`、`line`、`eye`、`lid`。其余都可省略，省略即沿用所选形态的默认骨骼比例与表现。写错的字段名会报错，不会被忽略。

顶层字段：`name`（菜单里显示，最多 24 个字，可用中文）、`author`、`description`、`voice`（调音量时的气泡文字，默认 `MEOW!`，非猫角色记得检查）。

**`voice` 和 `say` 转成大写后只能含 A 到 Z、`!`、`?`、`~`、`.` 和空格，最多 8 个字符。** 例如 `"OH!"`、`"BEEP!"` 或 `"..."`。它们控制气泡文字，音效另用第十一节的配置。

```toml
[colors]
fur = "#DE8F43"        # 必填。全身的底色
line = "#8A4B1C"       # 必填。部位交叠处的线，用比毛色深的同色系
eye = "#FFF3D6"        # 必填。眼睛
lid = "#4A2512"        # 必填。闭眼时的弧线
pupil = "#0F0806"      # 瞳孔。不写的话眼睛是空心圆环
mouth = "#7A1F2B"      # 张开的嘴
stripe = "#B65718"     # 写了就有整套虎斑条纹
ear_inner = "#F3B9BE"  # 耳朵内侧
head = "#DE8F43"       # 以下都是分部位换色，不写就跟 fur 一样
ears = "#5A3A22"
body = "#DE8F43"
front_legs = "#DE8F43"
back_legs = "#DE8F43"
paws = "#FBEEDC"       # 袜子
tail = "#DE8F43"
tail_tip = "#FBEEDC"

[shape]                # 相对内置猫的倍数
head_width = 1.0       # 0.7 到 1.35
head_height = 1.0      # 0.7 到 1.35
head_depth = 1.0       # 0.7 到 1.35
hips = 1.0             # 0.7 到 1.35
belly = 1.0            # 0.7 到 1.35
chest = 1.0            # 0.7 到 1.35
leg_length = 1.0       # 0.6 到 1.25
leg_width = 1.0        # 0.6 到 1.6

[ears]
shape = "pointed"      # pointed 尖、round 圆、floppy 垂、long 长、none 没有
length = 1.0           # 0.3 到 2.0
width = 1.0            # 0.5 到 1.8

[tail]
length = 1.0           # 0.05 到 1.5
radius = [4.6, 3.5, 1.9]  # 根部、中间、尖端，各 1 到 10

[eyes]
size = 1.0             # 0.4 到 1.6
spread = 1.0           # 0.5 到 1.8，越大越靠两侧
up = 0                 # -20 到 30，往上移多少度

[mouth]                # 嘴张开的位置。有口鼻部时要往前移，否则被盖住
size = 1.0             # 0.3 到 1.6
forward = 0            # -5 到 20
up = 0                 # -10 到 10

[habits]
sit_after = 6          # 静止多久开始坐下，1 到 3600 秒
lie_after = 13         # 必须大于 sit_after
sleep_after = 40       # 必须大于 lie_after，最多 7200 秒
gait = "step"          # step 走和跑，hop 像兔子那样跳，float 悬浮，glide 滑行
# 屏幕外边缘习性（均可省略，省略时按 morphology + gait 自动推导；双屏内侧拼接边自由穿过）
wall = "climb"         # 左右边框：climb 爬墙/爬树，cling 黏附滑行，hover 贴边悬停，none 仅防裁切
ceiling = "crawl"      # 顶部边框：crawl 四肢倒爬，hang 双前爪吊行摆荡，cling 黏附顶面，hover 顶部悬停，none 仅防裁切
edge_idle = "drop"     # 边缘静止：drop 抓几秒后松手落回桌面，stay 持续贴边/倒挂，hover 悬停
edge_drop_after = 5.5  # edge_idle = "drop" 时静止多少秒松手落下，0.5 到 60 秒
```

> 屏幕边缘习性选择原则：有真实动物原型时按习性选（如猫科 `climb + crawl + drop`、猴/树懒 `climb + hang + drop/stay`、犬/企鹅/兔 `none + none`、鸟 `hover + hover + hover`）；虚拟/幻想生物按材质与物理设定选（果冻/黏液/流体 → `cling + cling + stay`，翼/灵体/漂浮 → `hover + hover + hover`，敏捷利爪兽 → `climb + crawl`，长臂灵巧体 → `climb + hang`，厚重陆行或拿不准时保守选 `none`）。

### 运动与微动作（可选）

这些值是默认值。按角色需要挑选，先比较它静止、转身和急停时的样子。比如机械角色可关闭呼吸、摆动、耳朵抽动和眨眼。关闭视线跟随也可以保留姿势自带的眼神。

```toml
[motion]
inertia = 1.0       # 加减速时倾斜，0 到 2
bounce = 1.0        # 点击压缩和转身轻跳，0 到 2
turn_speed = 1.0    # 转向、关节响应、步频各 0.5 到 1.5
reaction_speed = 1.0
stride_rate = 1.0
follow_distance = 36 # 地面单位，24 到 64

[idle]
breathing = 1.0     # 呼吸幅度、抽耳、摆尾和身体摆动各 0 到 2
ear_twitch = 1.0
tail_sway = 1.0
sway = 1.0
breath_rate = 1.0   # 0.5 到 1.5
blinking = true
stretch = true       # 允许坐着时自动伸懒腰，有 sitting 动作时自动让位
blink_interval = [1.8, 4.5] # 秒，0.3 到 300
look_at_cursor = true
```

### 专属窝 `[nest]`

每只宠物都可以绑定自己独特的回窝休息样式（不写时默认是经典燕麦色毛绒圆窝）。挑一个和角色气质相配的窝，会让宠物更有个性：

```toml
[nest]
style = "cushion"      # 样式，见下表
outer = "#EFE3D0"      # 外圈/主体色，可省略（按样式默认）
inner = "#89A89B"      # 内垫/内部填充色，可省略
accent = "#B6865C"     # 点缀色：铭牌、花朵、编织纹、胶带、光环等，可省略
badge = "paw"          # 前沿小徽章，可省略（按样式默认）
scale = 1.0            # 大小倍数，0.8 到 1.15，默认 1.0
```

- `style` 可选：`cushion`（毛绒圆窝，适合猫狗和大部分宠物）、`box`（瓦楞纸箱配小毯子，适合猫和仓鼠）、`basket`（藤编圆篮，适合柴犬、小熊等田园感宠物）、`grass`（花草窝，适合兔子、狐狸、森林动物）、`cloud`（蓬松云朵窝，适合独角兽、小羊、梦幻角色）、`pad`（发光科技底座，适合机器人、外星人、科幻角色）。
- `badge` 可选：`paw`（爪印）、`star`（星星）、`heart`（爱心）、`flower`（小花）、`bone`（骨头）、`bolt`（闪电）、`none`（无徽章）。
- 配色建议：`inner` 要和宠物毛色拉开明暗或色相差距，这样宠物蜷在窝里睡觉时才不会被内垫吃掉轮廓。

### 加上去的立体部件 `[[parts]]`

口鼻部、鼻子、角、帽子、鬃毛、翅膀都用它拼。每个部件是一颗球，或者从 `from` 到 `to` 的一根圆头棍，两端粗细可以不同。

```toml
[[parts]]
on = "head"            # head、chest、hips、tail
from = [0, -6.5, 11]   # x, y, z，各 -45 到 45
to = [0, -6.2, 17]     # 不写就是一颗球
radius = 7.2           # 0.4 到 16
radius_to = 5.2        # 另一端的半径，不写就一样粗
color = "#FBEEDC"      # 不写就跟所在部位同色
mirror = false         # true 时在另一侧再来一个
```

原点和方向：
- `head`：头的中心。头是半径约 20.8 × 16 × 17.2 的椭球（再乘 `shape`），所以鼻子在 z 17 以外，头顶在 y 16 以上，脸颊在 x 20 左右。
- `chest`、`hips`：肩和胯的中心，z 朝头，y 朝背，半径约 14.5。背上的东西 y 要大于 14。
- `tail`：尾巴尖，z 继续朝外。

上限：镜像的算两个，总共 24 个；`parts` 里最多 5 种不同颜色。

### 画上去的花纹 `[[marks]]`

不改变轮廓，只是颜色：腮红、眉点、白肚皮、奶牛斑、背上的条纹。

```toml
[[marks]]
on = "head"
shape = "oval"
at = [44, -18]         # 头上：从脸正中往它的左边转多少度，再往上多少度
size = [3.4, 2.2]      # 两个半径，0.3 到 20
color = "#F6A9B1"
opacity = 0.6          # 0 到 1，不写是 1
mirror = true

[[marks]]
on = "body"
shape = "stripe"
at = [0.5, 10]         # 身上：0 是胯，1 是胸，两端可以到 -0.5 和 1.5；
to = [0.5, 80]         # 后一个是从脊背往它的左边转多少度，180 是肚皮
width = 1.8            # 中间最宽处的一半，0.3 到 8
color = "#4A2512"
mirror = true
```

头上的参考位置：眼睛约在 `[28, 7]`，嘴约在 `[0, -20]`，额头 `[0, 40]`，脸颊 `[46, -20]`。白肚皮用 `at = [0.5, 180]`，白胸口用 `at = [1.35, 180]`。上限 32 个，镜像的算两个。

## 五、习惯姿势 `[poses]`

在内置姿势上加一点偏移，让站姿、坐姿有自己的性格。能改的姿势：`stand`、`sit`、`lie`、`sleep`、`stretch`（坐着时内置的伸懒腰，定义 sitting 后不再自动触发）、`ball`（滚轮时团成球）、`fallen`（被晃晕后仰躺）。通道见下一节，但 `turn`、`flip`、`roll`、`mouth`、`reach_left`、`reach_right` 只能用在动作里。

```toml
[poses.stand]
tail_lift = 40         # 柴犬那样翘着卷起来的尾巴
tail_curl_up = 110

[poses.sleep]
ear_back = 45
```

## 六、自定义动作 `[[actions]]`

先看省略时的实际表现，再决定要覆盖哪些事件。下例展示如何写轨道、气泡和特效，可独立取舍。所有动作合计最多 64 个，每个动作至少要有轨道、气泡文字或特效中的一项。

### 必守的交互动作约定

设计自定义动作时，请遵守以下两条交互一致性规范，让鼠标操作手感自然、符合直觉：

1. **左键 / 右键 / 中键点击建议成组联动（`left_click`、`right_click`、`middle_click`）**：
   - 三者应构成**同一套主题、有对称呼应或递进关系的联动动作**，不要写成三个彼此割裂的孤立表演。
   - **左右对称或互补**：左键以左侧肢体/侧身起手（如左爪拍、左鳍挥、左翼扫、左倾轻顶），右键以右侧肢体呼应或承接互补（如右爪拍、右鳍招手、右翼轻扫、右侧歪头回应）。
   - **中键作为双侧合力或完整爆发**：由左右键的动作语汇升级而来（如双爪齐扑、双鳍高举欢呼、双翼合拍起跳、全身蓄力大弹跳），和左右键保持一致的视觉线索。
   - 若进一步自定义 `double_click` / `multi_click`，也顺着 `left_click` 的动作逻辑叠加连拍、幅度或收尾变招。
2. **滚轮动作尽量与“滚动 / 旋转 / 方向感”强相关（`scroll_up`、`scroll_down`、`scroll_end`）**：
   - 默认滚轮会让角色团成球并顺着滚轮方向连续翻滚；**除非角色有更贴合的滚动表现，否则优先继承内置打滚，或在 `overlay` 上叠加滚动细节**。
   - 若自定义 `scroll_up` / `scroll_down`，动作必须体现明确的滚动、旋转、翻跟头、陀螺自转、弹球滚跃或顺势上下推进感（优先用 `flip`、`roll`、`turn`、`squash`、`wobble_z` 等通道），且 **`scroll_up` 与 `scroll_down` 应呈相反方向对称**（如前翻 vs 后翻、顺时针 vs 逆时针、前倾滚冲 vs 后仰回卷）；`scroll_end` 用于收势刹车、回弹稳住重心。
   - 不要把滚轮事件做成与“滚动”毫无关系的静止动作、纯张嘴叫或随机卖萌。

```toml
[[actions]]
on = "left_click"      # 什么时候做，见下表
seconds = 0.9          # 时长，0.2 到 10
say = "WOOF!"          # 可省略
effect = "burst"       # 可省略。hearts 爱心，stars 星星，burst 指针处迸开的线

[actions.tracks]       # 每个通道一行关键帧 [时刻, 值]，时刻从 0 到 1
jump = [[0, 0], [0.25, -2], [0.5, 18], [0.75, 0, "hit"], [1, 0]]
ear_back = [[0, 0], [0.5, 40], [1, 0]]
```

### 触发

| `on` | 什么时候 | 未定义时的默认行为（供核对） |
|---|---|---|
| `left_click` | 按左键 | 伸左爪拍指针 |
| `right_click` | 按右键 | 伸右爪拍指针 |
| `middle_click` | 按中键 | 两只爪子一起拍 |
| `shake` | 轻轻摇晃鼠标，相当于抚摸 | 转一圈，打呼噜，冒爱心 |
| `hard_shake` | 用力摇晃鼠标 | 转晕摔倒 |
| `volume` | 调音量 | 显示 `voice` 气泡 |
| `standing` | 站着时，隔一阵一次 | 没有 |
| `sitting` | 坐着时，隔一阵一次 | 侧身伸懒腰 |
| `lying` | 趴着时，隔一阵一次 | 没有 |
| `sleeping` | 睡着时，隔一阵一次 | 没有 |
| `walk` | 走路时随步态循环 | 基础步态 |
| `run` | 奔跑时随步态循环 | 基础步态 |

- **事件和闲置动作**需要 `seconds`（0.2 到 10 秒）。同一触发默认从候选中随机选一项。要连贯表演可用下文的 `then`。自定义点击会占用播放时间，连点可能排队，关键反馈尽量让人尽早看见。
- **闲置时机。** 只有 `standing`、`sitting`、`lying`、`sleeping` 可写 `every = [最短, 最长]`（秒），最短在 0.5 到 3600 之间，最长不小于最短。站立默认 `[1.5, 4]`，其余默认 `[12, 30]`。进入稳定姿势后才开始等，切换姿势可能打断。默认第 6 秒坐下、第 13 秒趴下，若想看见坐姿小动作，需缩短间隔或延长坐姿。单独预览能播放不代表日常能等到。
- **步态叠加。** `walk`、`run` 使用 `on` 加 `tracks` 或附件轨道。同类轨道会一起生效，走跑交替时按速度混合。即使按序号预览，也要看叠加后的幅度。可用姿势通道及 `mouth`，不能用 `turn`、`flip`、`roll`、`reach_left`、`reach_right`。
### 事件与默认表现

其他 `on` 值按输入和状态触发。一次输入可产生多个事件。

- 左键 `double_click`、`multi_click`（相邻 0.35 秒内的第二次、第三次及以后）、`long_press`（0.5 秒）、`release`。首击不延迟。
- `drag_start`、`drag`、`drag_end`，滚轮 `scroll_up`、`scroll_down`、`scroll_end`。
- `move_start`、`move_stop`、`sharp_turn`、`sudden_stop`。
- `sit_down`、`lie_down`、`fall_asleep`、`wake`，以及 `nest_start`、`nest_arrive`、`in_nest`、`nest_leave`。
- `loading_start`、`loading`、`loading_end`，音量 `volume_up`、`volume_down`、`mute`、`unmute` 优先于 `volume`。方向未知时使用通用事件。

用 `[responses]` 配置事件，如 `scroll_up = "disable"`。省略时有动作就替换，否则继承。显式 `inherit` 只用内置表现，`replace` 使用自定义动作，`overlay` 同时保留内置表现，`disable` 不播放该项。姿势转换、指针跟随和回窝本身仍会执行。持续交互用 `drag`、`loading`、`in_nest` 循环。闲置和走跑不使用 responses。

### 变体、打断与分段（非步态动作可选）

在 `[[actions]]` 内、轨道表之前填写。先筛选条件和冷却，再取最高 `priority`（默认 0）的候选，按 `weight`（0.001 到 10000，默认 1）抽取。`avoid_repeat = true` 在同优先级还有选择时避开上一次。`cooldown` 从开始播放计秒（0 到 3600）。替换模式下没有候选时不回退猫动作。

```toml
[[actions]]
on = "right_click"
id = "peek"
seconds = 0.7
hold = [0.25, 0.65]
priority = 2
when = { recent_count_min = 3, within = 5 }
cooldown = 2
interruptible = true
[actions.tracks]
head_roll = [[0, 0], [0.5, 18], [1, 0]]
```

`when` 可加 `posture`（stand、sit、lie、sleep、moving、nest）。次数条件按同一事件最近 1 到 16 次计算，含本次，配 `within`（0.01 到 300 秒），不用于闲置。可另写低优先级的日常反应。`hold` 在指定的进度区间保持轨道中点，起止严格位于 0 和 1 之间。用 `then = "另一个唯一id"` 串联同一触发的后续动作，不能成环，后续段不参与随机抽取。

`interruptible` 控制后续点击是否可抢占主动作，或同事件能否重启叠加动作。拖动、重摇、回窝等状态切换优先。不同事件的局部动作可以并行，避免同时大幅修改相同关节。

### 通道

关节值是相对当前姿势的偏移，0 表示不改变。整身旋转、张嘴和伸向指针由专用通道控制。括号内单个数值表示正负上限，同类四肢的范围相同。

| 通道 | 正方向 |
|---|---|
| `turn` (1080) | 整个身子转圈，正数是从上往下看的顺时针 |
| `flip` (1080) | 翻跟头，正数往前，负数是后空翻 |
| `roll` (1080) | 侧滚，正数往它的右边 |
| `jump` (45) | 整个身子和四只脚离地，影子会变小 |
| `squash` (0.25) | 正数拉长，负数压扁 |
| `mouth` (0 到 1) | 张嘴 |
| `reach_left`、`reach_right` (0 到 1) | 前爪向指针伸展的程度，1 为最大。使用时会转向指针 |
| `hips_x`、`hips_y`、`hips_z` (25) | 胯：往左、往上、往前 |
| `chest_x`、`chest_y`、`chest_z` (25) | 胸：同上 |
| `head_x`、`head_y`、`head_z` (25) | 头：同上 |
| `hips_roll`、`chest_roll`、`head_roll` (60) | 往它的右边歪 |
| `head_yaw` (120) | 头往左转 |
| `head_pitch` (60) | 低头，负数是抬头 |
| `ear_back`、`ear_back_left`、`ear_back_right` (100) | 耳朵往后倒 |
| `ear_out`、`ear_out_left`、`ear_out_right` (100) | 耳朵往两侧倒 |
| `front_left_x`、`front_left_y`、`front_left_z` (40、60、40) | 左前爪：往左、往上、往前 |
| `front_right_x`、`front_right_y`、`front_right_z` | 右前爪 |
| `back_left_x`、`back_left_y`、`back_left_z` | 左后爪 |
| `back_right_x`、`back_right_y`、`back_right_z` | 右后爪 |
| `tail_lift` (120) | 尾巴根往上抬。站立时本来是 50 |
| `tail_curl_up` (270) | 尾巴越往尖端越往上卷。站立时本来是 55 |
| `tail_side` (120)、`tail_curl_side` (180) | 尾巴往左摆、往左卷。竖过垂直线的部分左右会反过来 |
| `tail_wave` (1) | 尾巴起伏的幅度，平时是 0.05 |
| `look_x`、`look_y` (1) | 眼珠往左、往上 |
| `eye_open` (1) | 平时是 1，`-0.9` 是眯上，`0.15` 是睁大 |
| `eye_happy` (1) | 到 `1` 时变成笑眼 |

### 关键帧的规矩

- 每个通道 2 到 24 个关键帧，时刻从 0 严格递增到 1。时刻不同可以取相同值来保持姿势。
- 非步态动作首尾的值必须是 0，这样动作前后接得上。`turn`、`flip`、`roll` 的结尾也可以是整圈，如 360、-360、720。
- `walk`、`run` 的首尾只要相等，不必是 0。
- 关键帧之间自动平滑。写成 `[0.4, 5, "hit"]` 表示猛地砸到这个值，`burst` 在各通道最早的 `"hit"` 时迸开，未标注时在进度 0.4 触发。

### 让动作读得出来（创作建议）

- 先找观众在小尺寸下看得见的部位。后脚被身体遮住时，可以让重心和耳尖传达那一下震动。若用户指定了跺脚，就保留跺脚，换角度或加强身体反应。
- 用时间表达态度。同样的转头，耳朵抢先、头突然跟上再停住，显得警觉；先眯眼，慢慢转到一半又收回，显得不情愿。把同一动作换个节奏试播，观察性格是否改变。
- 根据材质和重量选择预备、缓冲和跟随。松软的身体可以落地回弹，金属关节可以干脆停住，漂浮角色可以持续滑行。用接触点、支撑和轮廓判断可信度。无需统一下蹲幅度、滞后比例或时长。

## 七、完整例子：一只在草丛边寻踪的狐狸

这只狐狸追踪气味。右键时压低前身探鼻，尾巴随之扬起。闲站时偶尔抬头嗅风。左键等交互沿用默认行为。示例展示怎样把一个习惯贯穿不同场景，具体动作可随角色重写。

```toml
format = 1
name = "小狐狸"
author = "你的名字"
description = "一只对陌生气味格外好奇的小狐狸。"
voice = "YIP!"

[colors]
fur = "#E0702A"
line = "#8A3A10"
eye = "#2A150C"
pupil = "#0C0604"
lid = "#4A1F0C"
ear_inner = "#3A2018"
paws = "#3A2018"
tail_tip = "#FBF0E2"

[shape]
head_width = 0.96
head_height = 0.94
belly = 0.94
leg_length = 1.05
leg_width = 0.9

[ears]
shape = "pointed"
length = 1.05
width = 1.1

[tail]
length = 1.05
radius = [4.0, 8.0, 3.4]

[eyes]
size = 0.78
spread = 1.02

[mouth]
forward = 8.5
up = -1.5

[nest]
style = "grass"
outer = "#6D9B58"
inner = "#B7CE7E"
accent = "#E0702A"
badge = "star"

[poses.stand]
tail_lift = -35
tail_curl_up = -5

# 尖尖的口鼻部和鼻头
[[parts]]
on = "head"
from = [0, -5.5, 10]
to = [0, -5.8, 20]
radius = 7.0
radius_to = 3.6
color = "#FBF0E2"

[[parts]]
on = "head"
from = [0, -3.6, 23]
radius = 2.0
color = "#241410"

# 白脸颊、白胸口
[[marks]]
on = "head"
shape = "oval"
at = [44, -22]
size = [9, 6]
color = "#FBF0E2"
mirror = true

[[marks]]
on = "body"
shape = "oval"
at = [1.35, 180]
size = [12, 11]
color = "#FBF0E2"

# 贴近地面嗅两下，尾巴扬起保持平衡
[[actions]]
on = "right_click"
seconds = 0.68

[actions.tracks]
chest_y = [[0, 0], [0.24, -10], [0.69, -10], [1, 0]]
head_y = [[0, 0], [0.25, -21], [0.42, -16], [0.57, -21], [0.69, -21], [1, 0]]
head_z = [[0, 0], [0.25, 12], [0.69, 12], [1, 0]]
head_pitch = [[0, 0], [0.25, 26], [0.42, 14], [0.57, 26], [0.69, 26], [1, 0]]
tail_lift = [[0, 0], [0.32, 36], [0.70, 36], [1, 0]]
ear_back = [[0, 0], [0.28, 25], [0.72, 25], [1, 0]]

# 偶尔迎风抬鼻，保持片刻
[[actions]]
on = "standing"
seconds = 1.1
every = [2, 4]

[actions.tracks]
head_pitch = [[0, 0], [0.24, -22], [0.63, -22], [1, 0]]
head_y = [[0, 0], [0.24, 6], [0.63, 6], [1, 0]]
ear_out_right = [[0, 0], [0.32, 0], [0.48, 25], [1, 0]]
```

## 八、看预览时检查什么

- **看角色。** 缩到实际显示尺寸（默认约 80 点高）。先不看名字，在副本里尽量排除辅助气泡和特效的影响，能从轮廓、重心、动作顺序和停顿读出什么？如果拿掉文字就失去个性，试着强化角色特有的身体反应。文字本身就是表演时，保留它并检查可读性。
- **看节奏。** 总览是抽样图，骨骼动作特写也只采样 15 格。能播放时，按实际时序连续看起势、停顿、回位和循环接缝，试连点、移动中点击、停下到休息。允许相同画面持续多帧，检查有意停住时观众是否已看见反馈。只看了分镜就说明尚未验证实时手感。
- **看默认行为与交互约定。** 对照角色设定检查移动、点击、轻摇、重摇、滚轮、拖动、音量、加载、闲置和回窝。重点核对：
  - `left_click`、`right_click`、`middle_click` 是否形成对称、互补或双侧合力的成组联动，而不是彼此割裂的动作；
  - 滚轮动作（内置打滚或自定义 `scroll_up` / `scroll_down` / `scroll_end`）是否与滚动/旋转/方向感紧密贴合，且上下滚动方向一致对称；
  - 非猫角色是否残留不合性格的默认猫叫气泡或动作，按需调整。
- **看造型。** 检查正侧背面、闭眼张口、蜷缩和摔倒时的遮挡、穿插、悬空。口鼻挡住嘴时可调 `mouth.forward`。检查近白描边与毛色的对比。出现 `cut off` 时定位出界帧，调整部件、动作轨迹或缩放。
- **看休息。** 比较 `nest` 和 `in nest`，检查轮廓、内垫对比、大小与休息姿态。待机和睡眠也可以有辨识度，留出安静的时间。

## 九、多形态骨骼扩展（`format = 2`）

在文件头写 `format = 2` 并指定 `morphology`（`quadruped`、`biped`、`avian`、`blob`），即可解锁多种骨骼形态与专用身体模块。`format = 1` 默认等价于 `morphology = "quadruped"`。

### 形态专用外观配置

- **`[colors]` 扩展色位**：新增 `wings`（翅膀）、`arms`（双臂/双鳍）、`belly`（肚皮色块）、`beak`（喙）。
- **`[wings]`**（`avian` 默认 `feathered`，其余默认 `none`）：`style` 可选 `feathered`、`bat`、`fin`、`none`；`span`（0.4 到 1.8）、`width`（0.5 到 1.6）。
- **`[beak]`**（`avian` 默认 `short`，其余默认 `none`）：`style` 可选 `short`、`long`、`hooked`、`none`；`length`（0.4 到 2.0）、`width`（0.5 到 1.8）。有喙时发声会自动驱动下喙开合。
- **`[arms]`**（`biped` 默认 `arm`，其余默认 `none`）：`style` 可选 `arm`、`flipper`、`nub`、`none`；`length`（0.4 到 1.6）、`width`（0.5 到 1.6）。
- **`[blob]`**（用于 `blob`）：`roundness`（0.5 到 1.5）、`jiggle`（0 到 2.0）、`flatness`（0.5 到 1.5）。
- **`[tail]` 新增 `style`**：可选 `cylindrical`（圆柱长尾）、`fan`（鸟类扇形尾羽）、`none`（无尾）。
- **`[[parts]]` 新增挂点**：`wing_left`、`wing_right`、`arm_left`、`arm_right`、`foot_left`、`foot_right`。

### 多形态专用动作通道

在 `[poses.*]` 和 `[actions.tracks]` 中可直接驱动：
- 手臂/双鳍：`arm_left_x`、`arm_left_y`、`arm_left_z`、`arm_right_x`、`arm_right_y`、`arm_right_z`（与前爪槽位对应）
- 双足：`foot_left_x`、`foot_left_y`、`foot_left_z`、`foot_right_x`、`foot_right_y`、`foot_right_z`（与后爪槽位对应）
- 翅膀：`wing_flap`、`wing_flap_left`、`wing_flap_right`、`wing_sweep`、`wing_sweep_left`、`wing_sweep_right`（度，±90）
- 软体晃动：`wobble_x`、`wobble_z`（±20）

```toml
format = 2
morphology = "avian"
name = "小蓝鸟"
voice = "CHIRP!"

[colors]
fur = "#4FA3E3"
belly = "#F6F1E5"
wings = "#2E75B6"
beak = "#F4AC3D"
line = "#1E4B76"
eye = "#1B2432"
pupil = "#090D14"
lid = "#1E4B76"

[ears]
shape = "none"

[wings]
style = "feathered"
span = 1.08

[beak]
style = "short"

[tail]
style = "fan"

[[actions]]
on = "right_click"
seconds = 0.65
say = "CHIRP!"
effect = "notes"

[actions.tracks]
mouth = [[0, 0], [0.22, 1], [0.6, 0.9], [1, 0]]
wing_flap = [[0, 0], [0.3, 45], [0.65, -15], [1, 0]]
```

## 十、可动附件和表情

`[habits]` 的 gait 还可选 `float`（站立和移动时离地起伏）或 `glide`（滑行，无自动迈步），都可叠加 walk/run 轨道。用 `eye_open_left`、`eye_open_right` 各自调整左右眼开合，范围 -1 到 1。

```toml
[[parts]]
id = "wing"
on = "chest"
from = [10, 8, 0]
to = [32, 20, -8]
radius = 5
mirror = true
color = "#6496E0"

[[actions]]
on = "left_click"
seconds = 0.6
[actions.tracks]
eye_open_left = [[0, 0], [0.45, -1], [1, 0]]
[actions.parts.wing]
rotate_z = [[0, 0], [0.3, 55], [0.7, -15], [1, 0]]
```

附件 id 唯一，支持挂点 `head`、`chest`、`hips`、`tail`、`front_left`、`front_right`、`back_left`、`back_right`、`ear_left`、`ear_right`、`wing_left`、`wing_right`、`arm_left`、`arm_right`、`foot_left`、`foot_right`。方向以本地坐标为准，以 from 为轴心，变换后再镜像。可改 x、y、z（±45），rotate_x、rotate_y、rotate_z（±1080 度），scale（相对 1 的增量，-1 到 2，-1 隐藏）。附件关键帧同普通轨道，非步态首尾回零。需要淡出或变色时在部件上加 `foreground = true`，会渲染成前景贴片，始终盖在身体上。此时可用 opacity（-1 到 0 的增量），配 `tint_to = "#FFB960"` 可用 tint（0 到 1）过渡到目标色。需要真实遮挡的实体附件用 scale 收起。

## 十一、角色反馈（可选）

先挑角色需要的回应。例如邮差拖动时拿信封，到窝时冒出几片叶子，机械角色可以关闭爱心和呼噜线，改用信号灯。道具和声音仍服从用户的托盘开关。

```toml
[feedback]
prop = "letter"
accent = "#48A6CD"
hearts = false
purr = false
trail = true

[feedback.effects]
left_click = "spark"
nest_arrive = "leaves"

[feedback.sounds]
meow = "brush"
purr = "off"

[feedback.event_sounds]
right_click = "pat"
```

- 拖动道具 `prop` 可选 yarn（默认毛线球）、bone、letter、book、orb、off。开启托盘里的「拖动时玩毛线球」才会显示。道具共用抛出与回弹动作。
- `hearts`、`purr`（呼噜线）、`stars`、`impact`、`sleep`（睡眠符号）、`bubble`、`volume_badge` 分别控制视觉反馈，默认开启。`trail` 为移动拖尾，默认关闭。`accent` 指定新特效和道具的强调色。
- `effects` 将事件映射到短特效，同时触发时只显示最后触发的一项。也可在单个骨骼动作上写 `effect`，可选 hearts、stars、burst、spark、ripple、notes、leaves。持续拖动、加载和窝内休息只在进入时触发事件反馈。
- `sounds` 重新指定内置声音，`event_sounds` 在事件发生时优先选音。声音可选 meow、mew、pat、brush、fall、purr、sleep、off。要取消稍后落爪的声音，用 `sounds` 里的 `pat = "off"`。整只宠物静音用 `[feedback]` 下的 `silent = true`。只支持内置采样，预览与模拟不会发声。
