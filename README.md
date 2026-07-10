# elf-ctu

`elf-ctu` 是一个 Rust POC，用于追踪 C/C++ 构建和最终链接过程，从指定 ELF（macOS 本地验证时为 Mach-O）恢复实际参与链接的 `.c/.cc/.cpp` 翻译单元，并生成 LLVM 15 CTU 分析所需的输入。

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
