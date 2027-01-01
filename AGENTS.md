# AGENTS.md

## 范围

HelixDraw 把图形、文字和已经解析的公式节点排成图元，写出 SVG、HTML、PDF、PNG 或终端预览。
分工见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。语法解析、宏展开和表达式求值留在调用方。
图元使用逻辑像素，纵坐标向上。排版和写出共用 `helixdraw-ir` 的字体与量度。

## 修改与验收

- 与用户交流和 `docs/` 正文用中文。根目录 README、代码注释、诊断和 Git 提交信息用英文。
- 先说明要改什么及验证方式。新增能力或修复缺陷先补测试，先跑受影响的目标，交付前按[维护说明](docs/MAINTENANCE.md)核对工作区。
- 不用 `unsafe`。需要新增依赖时先说明原因，得到用户同意后再改清单。无法写出的内容应明确报错。
- 正文字体子集用 `tools/make_font_subset.py` 生成。更新随包文件时同时核对各包许可和解包后的测试。
- 变更记入 `CHANGELOG.md` 的 `Unreleased`。版本由用户决定，不代改版本、不打发布标签、不发布。
- 提交前核对 `git status` 与暂存差异。临时产物和 `ref/` 不进提交。一轮收尾提交一次，提交信息写入文件，标题后空一行，用 `git commit -F` 提交。未经用户要求不推送、不重写历史。
