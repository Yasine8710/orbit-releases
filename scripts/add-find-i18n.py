"""Merge the Orbit Find interface strings (scripts/find-i18n.json) into data/i18n/<lang>.json.

The tables in data/i18n are generated from Orbit's own sources; Orbit Find is new in Orbit-RS, so its strings live in
find-i18n.json and are merged in here. Safe to run again: existing entries are replaced, not duplicated.
Run: python scripts/add-find-i18n.py
"""
import json
import os

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
extra = json.load(open(os.path.join(root, 'scripts', 'find-i18n.json'), encoding='utf8'))
for lang, add in extra.items():
    path = os.path.join(root, 'data', 'i18n', f'{lang}.json')
    table = json.load(open(path, encoding='utf8'))
    have = {k: i for i, (k, _) in enumerate(table['exact'])}
    for k, v in add['exact']:
        if k in have:
            table['exact'][have[k]] = [k, v]
        else:
            table['exact'].append([k, v])
    patterns = {p['src']: i for i, p in enumerate(table['patterns'])}
    for p in add['patterns']:
        if p['src'] in patterns:
            table['patterns'][patterns[p['src']]] = p
        else:
            table['patterns'].append(p)
    with open(path, 'w', encoding='utf8', newline='\n') as f:
        json.dump(table, f, ensure_ascii=False, separators=(',', ':'))
    print(lang, len(table['exact']), len(table['patterns']))
