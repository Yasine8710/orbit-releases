"""Merge the Orbit Bar interface strings (scripts/bar-i18n.json) into data/i18n/<lang>.json.

Each exact row is [English, fr, es, de, ar]; each pattern carries one text per language. Orbit Bar is new in Orbit-RS, so its
strings live here instead of in the tables generated from Orbit's sources. Safe to run again: existing entries are replaced.
Run: python scripts/add-bar-i18n.py
"""
import json
import os

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
extra = json.load(open(os.path.join(root, 'scripts', 'bar-i18n.json'), encoding='utf8'))
langs = ['fr', 'es', 'de', 'ar']
for col, lang in enumerate(langs, start=1):
    path = os.path.join(root, 'data', 'i18n', f'{lang}.json')
    table = json.load(open(path, encoding='utf8'))
    have = {k: i for i, (k, _) in enumerate(table['exact'])}
    for row in extra['exact']:
        assert len(row) == 5 and all(row), row
        if row[0] in have:
            table['exact'][have[row[0]]] = [row[0], row[col]]
        else:
            table['exact'].append([row[0], row[col]])
    patterns = {p['src']: i for i, p in enumerate(table['patterns'])}
    for p in extra['patterns']:
        item = {'src': p['src'], 'to': p[lang], 'slots': p['slots']}
        if p['src'] in patterns:
            table['patterns'][patterns[p['src']]] = item
        else:
            table['patterns'].append(item)
    with open(path, 'w', encoding='utf8', newline='\n') as f:
        json.dump(table, f, ensure_ascii=False, separators=(',', ':'))
    print(lang, len(table['exact']), len(table['patterns']))
