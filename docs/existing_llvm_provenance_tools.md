# LLVM 编译与链接溯源工具速查

目标：从最终 ELF 恢复实际参与链接的翻译单元，并为 LLVM CTU 生成 source、编译参数、bitcode/AST 和 `externalDefMap.txt`。

## 工具特点对比

| 工具/能力 | 基本机制 | 构建系统适配 | 识别最终链接 TU | 保存编译参数 | 生成 LLVM IR | 静态库处理 | 主要限制 | 对 `elf-ctu` 的价值 |
|---|---|---|---:|---:|---:|---:|---|---|
| WLLVM | compiler wrapper 同时生成 native object 和 bitcode，把 bitcode 路径写入 object 专用 section | 高；通过替换 `CC/CXX` 接入 Make、CMake、configure 等 | 是 | 间接保存，侧重 bitcode 路径 | 是 | 支持 executable、library 和 archive 提取 | Python 实现；每个 TU 额外生成 bitcode；需要匹配的 LLVM 工具链 | 已验证“wrapper + object section + 最终产物提取”架构 |
| gllvm | WLLVM 的 Go 实现，并行生成 bitcode，使用 `get-bc` 提取和合并 | 高；`gclang/gclang++` 可作为编译器替代 | 是 | 间接保存，侧重 bitcode 路径 | 是 | 支持 object、executable、library 和 archive | 仅面向 Clang/LLVM；依赖 `objcopy`、`llvm-link`、`llvm-ar` | 最适合参考 wrapper、命令解析、section 和提取器实现 |
| Clang `-frecord-command-line` | 将 driver command line 写入 ELF `.GCC.command.line` | 中高；只需为所有编译命令增加一个 flag | 接近；取决于 linker 是否保留对应 section | 是，但不单独记录 cwd | 否 | 被抽取 member 的 section 理论上随 object 进入 ELF，需专项验证 | 仅 ELF；相对路径缺 cwd；strip/section GC 行为需验证 | 最低成本的轻量 provenance backend |
| Clang `-fembed-bitcode` | 在 native object 的 `.llvmbc` 中嵌入 LLVM bitcode | 中；需要统一追加编译 flag | object 级可用，最终 executable 保留不保证 | IR 中有部分模块信息，但不能替代原始 argv | 是 | object/archive 可携带；最终链接保留行为依赖工具链 | lld/gold 会忽略普通 `.llvmbc`；FatLTO 使用 `.llvm.lto` | 可作为 AST/bitcode 来源，不能单独替代 TU provenance |
| DWARF | 从 `DW_TAG_compile_unit`、line table 和 producer 信息恢复源文件 | 高；已有 `-g` 构建无需 wrapper | 通常可以 | 不完整 | 否 | 被链接 object 的 debug CU 通常进入最终 debug info | 依赖 `-g`；strip、split DWARF；`--show-sources` 包含头文件 | 适合作为已有 ELF 的降级发现后端 |
| Bear | 拦截 compiler invocation，生成 `compile_commands.json` | 高；适合不能原生导出 compilation DB 的构建系统 | 否，只得到参与编译的候选全集 | 是 | 否 | 不知道 archive 实际抽取了哪个 member | 沙箱、远程构建、macOS SIP 等环境可能限制拦截 | 可替代 Make capture，提供 source/object/argv 候选库 |
| scan-build | 替换 `CC/CXX` 为 fake compiler，在正常构建时附加分析 | 高；基本不理解具体构建系统 | 否 | 运行时可获得 | 否 | 不负责最终 member 溯源 | 部分构建不会遵守 `CC/CXX`；分布式构建有限制 | 证明通用 compiler-wrapper 接入方式可行 |
| `elf-ctu` 当前实现 | CMake linker launcher 或 Make compiler wrapper + link map + compile provenance | 中高；已支持 CMake 和 Make | 是 | 是 | 否 | 直接解析实际 `.a(member.o)` | 依赖 GNU ld/lld/Apple ld map；LTO 和 weak/strong provider 尚未完整支持 | 可融合 section backend、DWARF backend 和 CTU bundle 生成 |

## 选型建议

| 目标 | 推荐方案 |
|---|---|
| 从未经修改的项目获得 whole-program LLVM bitcode | 优先 gllvm，其次 WLLVM |
| 最小成本把编译命令带入 ELF | Clang `-frecord-command-line` |
| 同时保留 native object 和 LLVM bitcode | Clang `-fembed-bitcode`，但需验证最终链接保留 |
| 只有已生成且带 debug info 的 ELF | DWARF + `llvm-dwarfdump` |
| 构建系统不能生成 `compile_commands.json` | Bear 或 compiler wrapper |
| 精确识别静态库实际抽取的 `.c` | gllvm/WLLVM section 或 `elf-ctu` link map backend |
| 为 LLVM 15 CTU 生成完整输入 | `elf-ctu`：最终 TU 发现 + source/cwd/argv + `clang-extdef-mapping` |

## 1. WLLVM

WLLVM 使用 compiler wrapper 正常生成 native object，同时生成 bitcode，并把 bitcode 路径写入 object 专用 section。链接后，`extract-bc` 从 executable、library 或 archive 中恢复并合并 bitcode。

```sh
pip install wllvm

export LLVM_COMPILER=clang
export CC=wllvm
export CXX=wllvm++

./configure
make

extract-bc ./app
# 输出 ./app.bc
```

静态库：

```sh
extract-bc ./libfoo.a
extract-bc -b ./libfoo.a
```

参考：[WLLVM / whole-program-llvm](https://github.com/travitch/whole-program-llvm)

## 2. gllvm

gllvm 是 WLLVM 的 Go 实现，原理相同，并行生成 bitcode，适合直接参考其 compiler wrapper、object section 和 `get-bc` 实现。

```sh
go install github.com/SRI-CSL/gllvm/cmd/...@latest

export CC=gclang
export CXX=gclang++

./configure
make

get-bc ./app
# 输出 ./app.bc
```

检查命令解析：

```sh
gparse clang -Iinclude -DDEBUG -c src/foo.c -o foo.o
gsanity-check
```

参考：[gllvm](https://github.com/SRI-CSL/gllvm)

## 3. Clang `-frecord-command-line`

Clang 可以把每个 TU 的 driver command line 写入 ELF 的 `.GCC.command.line`。多个 object 链接后，该 section 可以包含多条以 `NUL` 结尾的命令。

```sh
clang -frecord-command-line -c src/foo.c -o foo.o
clang -frecord-command-line -c src/main.c -o main.o
clang main.o foo.o -o app
```

读取最终 ELF：

```sh
llvm-readelf --string-dump=.GCC.command.line ./app
```

或导出原始 section：

```sh
llvm-objcopy \
  --dump-section .GCC.command.line=commands.bin \
  ./app
```

限制：仅支持 ELF target；记录缺少独立 cwd；strip/section 清理需要专项验证。

参考：[Clang command line reference](https://clang.llvm.org/docs/ClangCommandLineReference.html)

## 4. Clang `-fembed-bitcode`

将 LLVM bitcode 嵌入 native object：

```sh
clang -fembed-bitcode -c src/foo.c -o foo.o
llvm-readelf --sections foo.o
```

ELF section：

```text
.llvmbc
```

导出 bitcode：

```sh
llvm-objcopy --dump-section .llvmbc=foo.bc foo.o
llvm-dis foo.bc -o foo.ll
```

注意：lld 和 gold plugin 会忽略普通 `.llvmbc`；FatLTO 使用 `.llvm.lto`。不能默认认为最终 executable 会保留所有 `.llvmbc`。

参考：[LLVM Bitcode File Format](https://llvm.org/docs/BitCodeFormat.html)

## 5. DWARF

已有 ELF 带完整 debug info 时，可以直接列出 DWARF 中提到的源文件：

```sh
llvm-dwarfdump --show-sources ./app
```

查看主编译单元：

```sh
llvm-dwarfdump --debug-info ./app | \
  rg 'DW_TAG_compile_unit|DW_AT_name|DW_AT_comp_dir|DW_AT_producer'
```

`--show-sources` 同时包含头文件和 inline 来源；恢复主 TU 时应读取每个 `DW_TAG_compile_unit` 的 `DW_AT_name + DW_AT_comp_dir`。

参考：[llvm-dwarfdump](https://llvm.org/docs/CommandGuide/llvm-dwarfdump.html)

## 6. Bear

当构建系统不能生成 `compile_commands.json` 时，用 Bear 拦截 compiler invocation：

```sh
bear -- make -j8
```

输出：

```text
compile_commands.json
```

Bear 解决 `source -> object -> compiler argv`，但不能判断静态库实际抽取了哪个 member，需要与 WLLVM/gllvm section、link map 或自定义 provenance section 组合。

参考：[Bear](https://github.com/rizsotto/Bear)

## 7. Clang scan-build 的 wrapper 模式

scan-build 通过替换 `CC/CXX` 使用 fake compiler，基本不依赖具体构建系统：

```sh
scan-build make -j8
scan-build cmake --build build
```

该模式可作为 `elf-ctu compiler-wrapper` 的通用接入参考。

参考：[Clang scan-build](https://clang.llvm.org/docs/analyzer/user-docs/CommandLineUsage.html)

## 8. 对 `elf-ctu` 的建议

优先实现：

```text
1. 读取 .GCC.command.line
2. 参考 gllvm，向 object 注入 TU ID/bitcode path section
3. sidecar DB 保存 source + cwd + compiler argv
4. 从最终 ELF 提取 TU ID
5. 生成 invocations.yaml + externalDefMap.txt
6. link map 作为 fallback 和交叉校验
```

推荐产物：

```text
app
app.link-provenance.json
app.ctu-provenance-section
ctu-sidecar/<tu-id>.json
ctu-bundle/sources.json
ctu-bundle/invocations.yaml
ctu-bundle/externalDefMap.txt
```

结论：WLLVM/gllvm 已验证“compiler wrapper + object 专用 section + 最终产物提取”路线。`elf-ctu` 可以复用该架构，把 bitcode path 扩展为稳定 TU ID，并补充 LLVM CTU 所需的完整编译命令与 external definition mapping。
