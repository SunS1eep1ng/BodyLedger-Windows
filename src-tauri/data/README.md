# 基础食物库

来源为 U.S. Department of Agriculture, Agricultural Research Service. **FoodData Central. SR Legacy, April 2018**. [USDA 数据集页面](https://fdc.nal.usda.gov/download-datasets)将本版列为 04/2018，FDC 条目中的 publication_date 另有记录。[授权声明](https://fdc.nal.usda.gov/)为公有领域 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)。数据文件不含用户餐食和私人食品标签。

`names.txt` 按 FDC ID 选择 360 条食品，逐条提供中文搜索名。`foods.json` 保留原始英文描述和 FDC 编号，用于核对食物品种、烹饪方式与可食部分。可在 [FoodData Central](https://fdc.nal.usda.gov/) 按 FDC 编号查询。

## 记账口径

`aliases.json` 为部分基础食物按 FDC 编号补充常用中文叫法。桌面、MCP 与命令行共用这些搜索名。营养成分仍来自 `foods.json`。大号水煮蛋支持按“个”或“份”换算，每个约 50 g 去壳可食部。

所有条目按每 100 g 可食部计算，包括饮料。实际包装标签和称重状态优先。重量不含骨、壳等未食用部分。大号水煮蛋另按 USDA 的 food_portion 表提供每份可食部重量参考。

| 字段 | USDA nutrient ID | 单位 |
|---|---:|---|
| 能量 | 1008 | kcal |
| 蛋白质 | 1003 | g |
| 脂肪 | 1004 | g |
| 总碳水 | 1005 | g |
| 膳食纤维 | 1079 | g |
| 糖 | 2000 | g |
| 饱和脂肪 | 1258 | g |
| 钠 | 1093 | mg |

在本版 SR Legacy 中，记账碳水取总碳水减去已报告的纤维。13 条纤维缺失的条目保留缺失值，并在备注标明暂用总碳水。其他可选营养素同样保留缺失。能量直接使用原始 kcal 数值。包装标签的碳水无需再减纤维。

## 更新与校验

在本目录用 Python 3.10 或更高版本运行，无第三方依赖。下载 [SR Legacy 2018-04 CSV 原始 ZIP](https://fdc.nal.usda.gov/fdc-datasets/FoodData_Central_sr_legacy_food_csv_2018-04.zip) 到仓库外，本地传入 ZIP 路径。以下命令假设文件在用户下载目录。

```powershell
$archive = Join-Path $HOME 'Downloads\FoodData_Central_sr_legacy_food_csv_2018-04.zip'
python generate.py $archive --check
```

脚本先验证固定的 SHA-256，再检查编号重复、必需字段缺失、营养数值和生成结果。维护者更新中文映射后，移除命令中的 `--check` 可重新生成 JSON。录入新食物时需核对英文描述与中文名称的品种、生熟和可食部条件。更换 USDA 发布版本前应另行检查授权、单位、字段与营养定义。
