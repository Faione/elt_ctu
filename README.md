# elf-ctu

`elf-ctu` 是一个 Rust POC，用于追踪 C/C++ 构建和最终链接过程，从指定 ELF（macOS 本地验证时为 Mach-O）恢复实际参与链接的 `.c/.cc/.cpp` 翻译单元，并生成 LLVM 15 CTU 分析所需的输入。

相关调研：[LLVM 编译与链接溯源工具速查](docs/existing_llvm_provenance_tools.md)。

支持两类构建：

- **CMake**：使用 `<LANG>_LINKER_LAUNCHER` 捕获链接，使用 `compile_commands.json` 回连 source/object/编译参数；
- **Make/自定义脚本**：使用 `compiler-wrapper` 同时捕获编译命令和链接命令，不要求构建系统原生生成 compilation database。

两个示例都构建同一个静态库：`used.c` 被最终 executable 引用，`unused.c` 虽然被编译并进入 `.a`，但未被 linker 抽取。正确结果只包含 `main.c + used.c`。

## 架构

```text
CMake                         Make/脚本
  |                               |
  | compile_commands.json         | compiler-wrapper compile records
  | linker launcher               | compiler-wrapper link record
  +---------------+---------------+
                  |
                  v
       *.link-provenance.json + *.link.map
                  |
                  v
       actual .o / .a(member.o)
                  |
                  v
          source + compile argv
                  |
                  v
 sources.json + invocations.yaml + externalDefMap.txt
```

## 基本原理

### 1. 为什么必须同时采集编译和链接

构建系统知道“哪些源文件属于某个 target”，但这不等于“哪些源文件参与了最终 ELF”。典型差异来自静态库：

```text
used.c   -> used.o   ┐
                     ├─> libcore.a ─> app.elf
unused.c -> unused.o ┘
```

如果 `app` 只引用 `used.o` 定义的符号，linker 只从 `libcore.a` 抽取 `used.o`。直接遍历 CMake target 或展开整个 `.a` 会错误地把 `unused.c` 也纳入分析。

因此工具组合两类事实：

- **编译事实**：`source.c -> object.o + cwd + compiler argv`；
- **链接事实**：最终链接实际加载了哪些 `.o` 和 `.a(member.o)`。

编译事实用于重放 Clang 解析，链接事实用于筛选真正参与最终产物的翻译单元。

### 2. 构建期采集

`link-launcher` 不代替 linker。它在原 compiler-driver 链接命令上增加 map 选项，然后执行原命令：

```text
原命令：clang main.o libcore.a -o app
执行：  clang main.o libcore.a -o app -Wl,-Map,app.link.map
```

同时记录：

- 原始和实际执行的 argv；
- 链接工作目录；
- 输出 artifact；
- linker/map 类型；
- map 文件路径和退出状态。

记录写入 `app.link-provenance.json`。只有真实命令成功后，编译 wrapper 才发布 compile provenance，避免失败构建污染后续分析。

### 3. CMake 与 Make 的输入差异

CMake 能生成标准 `compile_commands.json`，其中包含 source、output object、directory 和完整命令。因此 CMake 只需通过 `C_LINKER_LAUNCHER` 补充链接事实。

普通 Make 没有统一的 target/source 查询接口，也不一定生成 compilation database。`compiler-wrapper` 因此包装 `CC/CXX`：

- 参数含 `-c`：按编译处理，执行后记录 source、object 和 argv；
- 参数不含 `-c`：按链接处理，转入 `link-launcher` 逻辑。

两种来源最终都规范化为同一个 `CompileCommand` 数据结构，后续算法不再区分构建系统。

### 4. 从 link map 恢复实际输入

link map parser 当前识别：

```text
/path/main.o
/path/libcore.a(used.o)
/path/libcore.a[archive-index](used.o)   # Apple ld
```

map 中 section、symbol、cross-reference 可能多次提到同一 object，解析器会按首次出现顺序去重。静态库按具体 member 记录，而不是只记录 archive 路径。

### 5. object 与源文件关联

关联分两级：

1. 直接 `.o` 优先使用规范化后的完整输出路径匹配；
2. archive map 只给出 member 名时，使用 object basename 回连，但必须恰好只有一个候选。

如果两个 target 都产生 `util.o`，工具不会任意选择，而是将该 link input 放入 `unresolved_link_inputs`。这是完整性保护：错误关联会让 CTU 导入错误函数体，比少分析一个 TU 更危险。

### 6. 生成 LLVM CTU 输入

筛选得到的每个翻译单元用于生成两类 CTU 输入：

- `invocations.yaml`：保存 source 到原始编译 argv 的映射，供 LLVM 15 on-demand CTU 重建 AST；
- `externalDefMap.txt`：由 `clang-extdef-mapping` 生成，保存外部定义 USR 到 source/AST 的映射。

CMake 模式让 `clang-extdef-mapping -p` 直接读取 compilation database。Make 模式则重放捕获参数，同时删除只和 object 输出有关的参数：

```text
-c、-o、-MD、-MMD、-MF、-MT、-MQ、重复 source 参数
```

target、语言标准、宏定义、include、sysroot 等影响 AST 语义的参数会保留。

### 7. 为什么重复 USR 必须停止

LLVM 15 的 `externalDefMap.txt` 要求每个 lookup USR 唯一。weak/strong 同名定义、多个候选库或错误扩大的源文件集合都可能产生重复 USR。

CTU 是源码级函数体导入机制，不是 linker 模拟器。当前实现发现不同 source 提供同一 USR 时会生成 `conflicts.json` 并停止，不会按输入顺序选择一个定义。未来支持 weak/strong 自动裁决时，也应读取 link map 的最终 symbol provider，而不是自行复刻链接规则。

### 8. 完整性判断

`manifest.json` 中两个字段用于快速判断结果：

```text
selected_source_count
unresolved_link_input_count
```

`unresolved_link_input_count == 0` 表示所有已解析的 C/C++ link inputs 都能回连编译记录；它不表示预构建库、LTO bitcode 或未被当前 map parser 识别的输入已经自动获得源码。详细结果应以 `sources.json` 为准。

## 构建 Rust 工具

```sh
cd elf_ctu_demo
cargo build
```

CLI：

```text
elf-ctu link-launcher     # CMake 链接 launcher
elf-ctu compiler-wrapper # Make 编译器/链接器 wrapper
elf-ctu bundle           # 生成 CTU bundle
```

## CMake 示例

要求 CMake 3.21+，推荐 Ninja 或 Unix Makefiles：

```sh
cd elf_ctu_demo

cmake -S examples/cmake -B examples/cmake/build -G Ninja \
  -DCMAKE_BUILD_TYPE=Debug \
  -DELF_CTU_TOOL="$PWD/target/debug/elf-ctu"
cmake --build examples/cmake/build
./examples/cmake/build/cmake_demo
```

生成 provenance-only bundle：

```sh
./target/debug/elf-ctu bundle \
  --artifact examples/cmake/build/cmake_demo \
  --compile-commands examples/cmake/build/compile_commands.json \
  --output examples/cmake/build/ctu-bundle \
  --skip-extdef
```

预期：

```json
{
  "selected_source_count": 2,
  "selected_sources": [".../main.c", ".../used.c"],
  "unresolved_link_input_count": 0,
  "extdef_status": "skipped"
}
```

## Make 示例

Makefile 将 `CC` 的实际调用包装为：

```text
elf-ctu compiler-wrapper --real-compiler cc --capture-root build/capture -- <原参数>
```

运行：

```sh
cd elf_ctu_demo
make -C examples/make ELF_CTU_TOOL="$PWD/target/debug/elf-ctu" verify
./examples/make/build/make_demo
```

`verify` 会构建程序、生成 bundle，并断言：

- 包含 `main.c`；
- 包含 `used.c`；
- 不包含 `unused.c`；
- 没有 unresolved link input。

Make bundle 的等价命令：

```sh
./target/debug/elf-ctu bundle \
  --artifact examples/make/build/make_demo \
  --capture-root examples/make/build/capture \
  --output examples/make/build/ctu-bundle \
  --skip-extdef
```

## 生成完整 LLVM 15 CTU bundle

当前机器没有 `clang-extdef-mapping` 时使用 `--skip-extdef`。在 LLVM 15 环境中删除该参数，并让工具位于 `PATH`，或显式指定：

```sh
./target/debug/elf-ctu bundle \
  --artifact /path/to/app.elf \
  --compile-commands /path/to/build/compile_commands.json \
  --output /path/to/ctu-bundle \
  --clang-extdef-mapping /path/to/llvm-15/bin/clang-extdef-mapping
```

Make 项目改用 `--capture-root`：

```sh
./target/debug/elf-ctu bundle \
  --artifact /path/to/app.elf \
  --capture-root /path/to/capture \
  --output /path/to/ctu-bundle \
  --clang-extdef-mapping /path/to/llvm-15/bin/clang-extdef-mapping
```

对于 CMake，工具让 `clang-extdef-mapping -p` 读取 compilation database。对于 Make，工具直接复用 wrapper 捕获的语义编译参数，并移除 `-c`、`-o`、依赖文件生成参数和重复 source 参数。

输出：

```text
ctu-bundle/
  sources.json
  invocations.yaml
  externalDefMap.txt
  manifest.json
  conflicts.json        # 仅在重复 USR 时生成
```

遇到重复 USR 时工具会停止，不会任意选择 weak/strong provider。

## Rust 模块

| 模块 | 职责 | 测试重点 |
|---|---|---|
| `capture` | link launcher、Make compiler wrapper、provenance 写入 | 编译/链接分类、source 识别、平台 map 参数 |
| `compile_db` | CMake compilation database、Make capture records | `arguments`/`command` 两种格式、路径规范化 |
| `link_map` | GNU ld/lld/Apple ld map 解析 | object、archive member、Apple archive index、去重 |
| `matcher` | link input 回连 compile command | 精确 object、唯一 member basename、歧义拒绝 |
| `extdef` | 执行并合并 `clang-extdef-mapping` | 排序、重复 USR、非法格式、Make 参数清洗 |
| `bundle` | 输出 sources/invocations/manifest | LLVM 15 invocation YAML 形状 |
| `path_util` | 输出参数与路径处理 | `-o` 两种形式、追加产物后缀 |

运行规范检查：

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

当前共有模块单元测试和跨模块 pipeline 集成测试；两个真实构建示例作为端到端验收。

## 产物与完整性

链接后，executable 旁生成：

```text
app.link.map
app.link-provenance.json
```

Make compile records位于 `--capture-root` 下，以 object path 的哈希分目录存储，支持并行构建和绝对输出路径。

Linux 上 launcher 为 compiler driver 添加 GNU ld/lld 常用的 `-Map` 和 `--cref`；macOS 添加 Apple ld `-map`，用于本机验证相同的数据流。

## 当前边界

- 首期支持 C/C++、非 LTO、GNU ld/lld/Apple ld 常见 map 格式。
- CMake 路径要求 `compile_commands.json`，主要面向 Ninja/Makefile generator。
- Make 路径要求所有相关编译和最终链接都经过 `compiler-wrapper`。
- imported/prebuilt archive 没有对应编译记录时保留为 unresolved input。
- archive 中存在同名 object member 时不会猜测，保留为 unresolved。
- `UNITY_BUILD` 的真实 TU 是生成的 unity source。
- weak/strong、COMDAT 的自动 provider 裁决尚未实现；重复 USR 会生成 `conflicts.json` 并停止。
