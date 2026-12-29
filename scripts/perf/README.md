# macOS 桌面性能回归

需要登录图形桌面、Python 3、Rust 和带有 `RUSAGE_INFO_V6` 的 macOS SDK。脚本只使用标准库和系统框架，无需 sudo。首次使用建议先测共享桌面负载，再测应用。测试窗口透明、鼠标穿透，运行时会出现临时托盘图标。保留正在使用的应用和设置时，请把它们记为背景负载。

## 直接测普通 Release

```sh
cargo build --release --locked --bin cat-cursor
python3 -B scripts/perf/monitor.py --desktop --seconds 30 --out /tmp/paw-desktop.csv
python3 -B scripts/perf/monitor.py --binary target/release/cat-cursor --seconds 90 --out /tmp/paw.csv -- --cat black --size 100
python3 -B scripts/perf/report.py /tmp/paw.csv --start 45
```

也可以用 `--pid 12345` 替换 `--binary …`，附加到现有实例，不发送信号。输出文件须为新路径。默认每秒采样一次。指定 `--interval 0.2` 可细看启动，采样本身会更频繁。用 `--seconds 3600` 测长时趋势。启动子进程会追加 `--follow --seconds N`，沿用已有的限时运行逻辑，跳过自启动同步、自动更新和入场。可单独传 `-- --demo`，前 9 秒后指针会停止。

## 加上帧、阶段耗时和可重复输入

```sh
cargo build --release --locked --features perf --bin cat-cursor
python3 -B scripts/perf/run.py --out /tmp/paw-a suite
python3 -B scripts/perf/report.py /tmp/paw-a
python3 -B scripts/perf/report.py /tmp/paw-a/idle.csv --start 3 --stop 39
python3 -B scripts/perf/report.py /tmp/paw-a/idle.csv --start 16 --stop 41 --keys display_hz,states,cpu,p95,fp,rss,cat_hz
python3 -B scripts/perf/report.py /tmp/paw-a/idle.csv --start 45 --json
python3 -B scripts/perf/report.py /tmp/paw-a/steps.csv --keys poll95_ms,position95_ms,present95_ms
```

`run.py` 支持 `--binary`、`--pet`、`--size`、`--interval` 和 `--seconds`。默认时长适用于黑猫。可以只列需要的场景，比如 `move fast steps`。每次使用新目录，保存二进制 SHA-256、命令参数、系统版本、进程 CSV 和按 tick 缓冲写入的 `.frames`。等待子进程结束再分析帧。默认报告覆盖整个进程采样区间，包括初始化。区间边界取最近的外部样本。最初几秒和状态切换应单独看。

| 场景 | 输入及范围 |
| --- | --- |
| desktop | 不启动进程，只测 WindowServer |
| live | 读真实鼠标和系统信号。手动操作时可用于采集系统事件路径 |
| intro | 在限时进程内强制播放既有入场，仍跳过日常自启动和更新逻辑 |
| idle | 静置 70 秒，自然坐下、趴下和睡眠。默认黑猫可取 3–39 秒包含小动作、16–41 秒纯待机、45 秒后睡眠。检查实际状态 |
| move / fast | 125 Hz 时间格上的缓慢和快速变向曲线。只在应用实际采样时取值 |
| click / drag / scroll | 周期性左键、按压并移动、60 Hz 时间格上交替方向的滚动脉冲 |
| steps | 每 1.37 秒跳变 300 点，测到轮询、猫窗口移动请求返回和首个提交的时间 |
| nest / hidden | 1 秒后请求回窝或隐藏。建议分别从 8 秒、5 秒后看稳定段 |
| toy / play | 启用毛线球后静置，或等待初始弹跳再扫过毛线球 |
| cycle | 每分钟循环移动、玩具、回窝、唤醒、隐藏、恢复。默认 600 秒，单独运行 |

`suite` 串行跑除 `cycle` 以外的场景。脚本指定跟随模式。除 `live` 外，回放保留真实系统轮询，在进入控制器前替换输入，关闭声音和滑动回窝，只有指定场景启用玩具。不会向系统投递事件，也不会模拟外部应用处理鼠标事件的负载。全屏自动隐藏沿用设置。主显示器应能容纳以 (620, 460) 为中心的测试轨迹。检查 `states`，意外进入全屏隐藏或手动改变状态的样本应分开分析。

默认构建不编译跟踪模块。启用 `perf` 后也需要显式设置 `PAW_TRACE` 和有限的 `--seconds` 才记录数据。手动调用时 `PAW_SCENARIO` 默认为 `live`。不记录输入坐标、文字、其他窗口标题或屏幕内容。帧文件含按键是否按住、滚动是否发生、位移时间和跟随距离，分享前请检查内容。

## 版本对比

先把启用了同一诊断代码的两个构建分别另存为 `/tmp/paw-old` 和 `/tmp/paw-new`。保持宠物、尺寸、显示器刷新率、鼠标模式、窗口背景、编译参数和电源环境一致。避免并发编译。至少跑 A、B、B、A 四轮，分开报告各轮散布和平均值。

```sh
python3 -B scripts/perf/run.py --binary /tmp/paw-old --out /tmp/paw-old-1 idle move fast steps
python3 -B scripts/perf/run.py --binary /tmp/paw-new --out /tmp/paw-new-1 idle move fast steps
python3 -B scripts/perf/report.py /tmp/paw-old-1 /tmp/paw-new-1 --start 3 --delta
python3 -B scripts/perf/report.py /tmp/paw-old-1/idle.csv /tmp/paw-new-1/idle.csv --start 45
python3 -B scripts/perf/test_report.py
```

`--delta` 在同名场景的两行实测值后增加 B 减 A 的差值。直接指定两个 CSV 时也可以用不同文件名。CPU 差值单位是百分点。用 `--keys seconds,display_hz,screen_min,screen_max,inactive_samples,overlay_samples,states,frames,miss_hz` 核对采样时长、启动时显示模式、外部采集到的主屏刷新率范围、各状态的循环数、成功提交和每秒失败次数。主屏休眠或未激活的采样点数由 inactive_samples 给出。报告会提示此类样本、主屏刷新率变化和差值对照中的刷新率不一致。

主屏活动时仍可能有覆盖桌宠的高层窗口。外部采样器按采样频率检查主屏上方的窗口层级与矩形，仅保存布尔标记。`overlay_samples` 是检测到有高于桌宠的窗口覆盖整个主屏的采样点数。该条件不能判断不透明度、局部遮挡或每个 drawable 是否可见。出现提示时应复核桌面环境，必要时重测。值缺失代表未采集到这个指标。可变刷新率可能没有固定数值。全量结构化数据用 `--json` 导出。

在有图形会话的 Apple Silicon Mac 上，可单独运行映射缓冲区饱和和回退测试。

```sh
cargo test --locked --lib mapped_uniforms_reuse_slots_and_fall_back_when_busy -- --ignored
```

如需继续用同一个 target 目录运行普通版，完成后执行 `cargo build --release --locked --bin cat-cursor`。这一步会恢复未编译诊断模块的产物。

## 指标与边界

- `cpu` 为进程用户态与内核态累计时间差除以实测墙钟时间，使用 Mach 时基换算，单逻辑核为 100%。`p95` 和 `peak` 是采样区间 CPU 的最近秩 P95 和最大值。长任务另看 `minstr_s`、`mcycles_s`，频率和调度会影响同样工作所需的 CPU 时间。
- `fp` 和 `rss` 是采样平均 MiB。后缀 `_peak` 为区间采样峰值，`_change` 为末减初。`lifetime_peak` 是内核报告的进程生涯 Physical Footprint 高水位。二者含义不同，不能相加。
- `wake_s`、`idle_wake_s` 分别为所有线程合计的中断唤醒、平台空闲唤醒计数每秒增量。这两个轻量计数器无法覆盖所有唤醒原因。要统计调度器从等待到可运行的转换，可另外用 Instruments 的 System Trace 对单一测试进程采样。`threads` 和 `threads_peak` 是平均与峰值线程数。`switch_s` 是上下文切换。不要把这三者或事件循环次数等同。`mW` 来自 `ri_energy_nj` 增量，是进程能量记账的平均功率，不能代表整机功耗。
- `gpu_ms_s` 为 Apple AGX 驱动按 PID 汇总的 `accumulatedGPUTime` 增量，按纳秒折算成毫秒/秒。仅供同机趋势比较，包含驱动记账，与命令执行时间、GPU 利用率及屏幕呈现时间不同。只看首个加速器，字段为驱动实现细节，缺失或回退的区间跳过，查看 `gpu_samples`。不支持时显示缺失值。
- `ws_` 为 WindowServer 整个进程，仅供对照。CPU 用 `ps time` 差分，粒度约 0.01 秒。桌面其他应用、屏幕刷新和采样器都会影响结果。不能把它全部归给桌宠。
- `tick_hz` 为实际执行的循环数，`moves_hz` 为全部窗口位置设置请求，`cat_hz` 为主角或入场窗口成功提交次数。`bed_hz` 包括入场足迹。`toy_hz`、`dot_hz` 和 `miss_hz` 分别为玩具、指针点和未成功绘制。提交不等于上屏。间隔 `gap50/95/99` 和 `worst_ms` 以毫秒计，`over50/100` 是超过对应毫秒数的次数，睡眠低频帧要结合状态解读。
- `dist50/95/99` 为提交时鼠标到宠物逻辑锚点的距离，macOS 单位为点，包含设计留距。阶跃的 `poll`、`position`、`present` 分别截止到首次采样、移窗请求返回和首张新画面提交。各有 50、95、99 分位，单位毫秒。另看三列 `*_count` 确认事件数。延迟不含真实设备上报、合成和屏幕扫描等成本。`*_ms_s` 阶段用墙钟时间，含等待，`draw` 包含其中的窗口移动，不能直接相加。外部进程时钟从创建子进程前开始，帧时钟从 `App::new` 开始，分析窗口边缘可能相差几毫秒。
