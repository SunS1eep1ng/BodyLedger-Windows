"""Reproduce foods.json from the official USDA SR Legacy CSV archive (stdlib only)."""

import argparse
import csv
import hashlib
import io
import json
import zipfile
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DATASET = "FoodData_Central_sr_legacy_food_csv_2018-04"
ZIP_SHA256 = "b80817294b8850530aaedf2e515c02593b1824f763a0ff356e5c2081643e6fd0"
FIELDS = {
    "1008": "kcal", "1003": "protein", "1004": "fat", "1005": "totalCarbs",
    "1079": "fiber", "1093": "sodium", "1258": "saturated", "2000": "sugar",
}


def rows(z, table):
    with z.open(f"{DATASET}/{table}.csv") as f:
        yield from csv.DictReader(io.TextIOWrapper(f, encoding="utf-8-sig"))


def read_nutrients(z, codes):
    values = {code: {} for code in codes}
    for row in rows(z, "food_nutrient"):
        code, key, amount = row["fdc_id"], FIELDS.get(row["nutrient_id"]), row["amount"]
        if code not in values or not key or not amount:
            continue
        if key in values[code] or not 0 <= Decimal(amount) <= 100_000:
            raise ValueError(f"{code} has duplicate or invalid {key}")
        values[code][key] = Decimal(amount)
    return values


def generate(archive):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != ZIP_SHA256:
        raise ValueError("Unexpected dataset checksum. Verify the SR Legacy release before updating.")
    names = {}
    for line in (ROOT / "names.txt").read_text(encoding="utf-8").splitlines():
        code, name = line.split(maxsplit=1)
        if not (code.isdigit() and len(code) == 6) or code in names or name in names.values():
            raise ValueError(f"Invalid or duplicate mapping: {line}")
        names[code] = name
    with zipfile.ZipFile(archive) as z:
        descriptions = {r["fdc_id"]: r["description"] for r in rows(z, "food")}
        nutrients = read_nutrients(z, names)
        egg = next(r for r in rows(z, "food_portion")
                   if r["fdc_id"] == "173424" and r["modifier"] == "large" and r["amount"] == "1")
    for code, name in names.items():
        data = nutrients[code]
        if not {"kcal", "protein", "fat", "totalCarbs"} <= data.keys():
            raise ValueError(f"{code} is missing essential nutrients")
        data["carbs"] = data["totalCarbs"] - data.get("fiber", Decimal(0))
        if data["carbs"] < 0:
            raise ValueError(f"{code}: reported fiber exceeds total carbohydrate")
        note = f"USDA SR Legacy 2018-04 · FDC {code} · {descriptions[code]}"
        if "fiber" not in data:
            note += "。纤维未知，暂按总碳水记账"
        if code == "173424":
            data["grams"] = Decimal(egg["gram_weight"])
            note += f"。大号鸡蛋每份约 {data['grams']} g 可食部"
        yield {
            "id": f"usda-{code}", "rev": 0, "kind": "food", "code": code, "name": name,
            "source": "usda", "unit": "g", "basis": 100, "note": note,
            **{k: float(v) for k, v in sorted(data.items())},
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    entries = list(generate(args.archive))
    content = "[\n" + ",\n".join(
        json.dumps(food, ensure_ascii=False, separators=(",", ":")) for food in entries
    ) + "\n]\n"
    output = ROOT / "foods.json"
    if args.check:
        if output.read_text(encoding="utf-8") != content:
            raise SystemExit("foods.json differs from generated data")
    else:
        output.write_text(content, encoding="utf-8", newline="\n")
    print(f"Verified {len(entries)} USDA reference foods.")


if __name__ == "__main__":
    main()
