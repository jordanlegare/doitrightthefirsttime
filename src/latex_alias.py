"""Postprocess LuaLaTeX PDFs without changing glyph codes or positions.

Requires pypdf 5.9.x and fontTools 4.x. Never publish the intermediate PDF
if remapping or font validation fails. Not encryption or OCR protection.
"""
import io
import hashlib
import re
import sys
from fontTools.ttLib import TTFont
from pypdf import PdfReader, PdfWriter
from pypdf.generic import (ArrayObject, ContentStream, DictionaryObject,
                           NameObject, NumberObject, StreamObject, TextStringObject)


def remap_cmap(data, aliases):
    """Expand LuaTeX bfchar/bfrange entries into an alias-only Identity-H map."""
    entries = {}
    blocks = re.findall(rb'(\d+)\s+begin(bfchar|bfrange)\b(.*?)end\2\b', data, re.S)
    if len(blocks) != data.count(b'beginbfchar') + data.count(b'beginbfrange'):
        raise ValueError('Unsupported CMap blocks')
    for count, kind, block in blocks:
        block = re.sub(rb'%[^\r\n]*', b'', block)
        tokens = re.findall(rb'<[0-9a-fA-F]+>|\[|\]', block)
        if re.sub(rb'<[0-9a-fA-F]+>|\[|\]|\s+', b'', block):
            raise ValueError('Unsupported CMap syntax')
        pos = 0

        def hex_token():
            nonlocal pos
            t = tokens[pos]
            pos += 1
            if not t.startswith(b'<'):
                raise ValueError('Expected CMap hex token')
            return bytes.fromhex(t[1:-1].decode('ascii'))

        def add(src, dst):
            if len(src) != 2 or src in entries:
                raise ValueError('Unexpected CID mapping')
            plain = dst.decode('utf-16-be')
            encoded = ''.join(aliases.get(c, c) for c in plain)
            if not encoded or any(c not in (' ', '\u00a0') and c not in allowed for c in encoded):
                raise ValueError('Unsupported Unicode in generated font ToUnicode map')
            entries[src] = encoded.encode('utf-16-be')

        allowed = set(aliases.values())
        for _ in range(int(count)):
            lo = hex_token()
            if kind == b'bfchar':
                add(lo, hex_token())
                continue
            hi = hex_token()
            if len(lo) != 2 or len(hi) != 2:
                raise ValueError('Expected 2-byte CID range')
            a, b = int.from_bytes(lo, 'big'), int.from_bytes(hi, 'big')
            if b < a:
                raise ValueError('Reversed CID range')
            if tokens[pos] == b'[':
                pos += 1
                for code in range(a, b+1):
                    add(code.to_bytes(2, 'big'), hex_token())
                if tokens[pos] != b']':
                    raise ValueError('Invalid CMap array')
                pos += 1
            else:
                dst = hex_token()
                start = int.from_bytes(dst, 'big')
                for code in range(a, b+1):
                    add(code.to_bytes(2, 'big'), (start + code-a).to_bytes(len(dst), 'big'))
        if pos != len(tokens):
            raise ValueError('Invalid CMap entry count')
    if not entries:
        raise ValueError('No generated font mappings found')
    lines = ['/CIDInit /ProcSet findresource begin', '12 dict begin', 'begincmap',
             '/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def',
             '/CMapName /SansAIAliases def', '/CMapType 2 def',
             '1 begincodespacerange', '<0000> <FFFF>', 'endcodespacerange']
    pairs = sorted(entries.items())
    for start in range(0, len(pairs), 100):
        chunk = pairs[start:start+100]
        lines += [f'{len(chunk)} beginbfchar']
        lines += [f'<{a.hex().upper()}> <{b.hex().upper()}>' for a,b in chunk]
        lines += ['endbfchar']
    lines += ['endcmap', 'CMapName currentdict /CMap defineresource pop', 'end', 'end']
    return ('\n'.join(lines)+'\n').encode('ascii')


def strip_font_cmap(data, aliases):
    """Keep the original glyph indices, outlines, metrics, and PUA cmap entries."""
    ttf = TTFont(io.BytesIO(data), recalcBBoxes=False, recalcTimestamp=False)
    before = ttf.getGlyphOrder()
    cmap = ttf.getBestCmap()
    if not cmap:
        raise ValueError('Generated TTF missing Unicode cmap')
    for plain, alias in aliases.items():
        if ord(plain) in cmap and cmap.get(ord(alias)) != cmap[ord(plain)]:
            raise ValueError('Generated font alias points to a different glyph')
    keep = {ord(c) for c in aliases.values()} | {32, 160}
    for table in ttf['cmap'].tables:
        if not table.isUnicode():
            raise ValueError('Unexpected generated font cmap encoding')
        table.cmap = {cp:g for cp,g in table.cmap.items() if cp in keep}
    if 'post' in ttf and ttf['post'].formatType != 3.0:
        ttf['post'].formatType = 3.0
    ttf['OS/2'].usFirstCharIndex = min(keep)
    ttf['OS/2'].usLastCharIndex = max(keep)
    out = io.BytesIO()
    ttf.save(out, reorderTables=False)
    ttf.close()
    check = TTFont(io.BytesIO(out.getvalue()))
    if len(check.getGlyphOrder()) != len(before):
        raise ValueError('Glyph count changed')
    if any(cp not in keep for table in check['cmap'].tables for cp in table.cmap):
        raise ValueError('Plaintext cmap entries remain')
    check.close()
    return out.getvalue()


def strip_properties(obj):
    if isinstance(obj, DictionaryObject):
        for key in ('/ActualText', '/Alt', '/E', '/Metadata', '/PieceInfo'):
            obj.pop(NameObject(key), None)
        for value in list(obj.values()):
            if isinstance(value, (DictionaryObject, ArrayObject)):
                strip_properties(value)
    elif isinstance(obj, ArrayObject):
        for value in obj:
            if isinstance(value, (DictionaryObject, ArrayObject)):
                strip_properties(value)


def strip_content(stream, pdf):
    content = ContentStream(stream, pdf)
    changed = False
    for operands, op in content.operations:
        if op in (b'BDC', b'DP') and len(operands) == 2 and isinstance(operands[1], DictionaryObject):
            for key in ('/ActualText', '/Alt', '/E'):
                if NameObject(key) in operands[1]:
                    del operands[1][NameObject(key)]
                    changed = True
    if changed:
        stream.set_data(content.get_data())


def generated_signature(obj, families):
    """Fingerprint the exact serialized mapping and embedded font program."""
    if not isinstance(obj, DictionaryObject) or obj.get('/Type') != '/Font':
        return None
    name = str(obj.get('/BaseFont', '')).lstrip('/').split('+')[-1]
    if name not in families or obj.get('/Subtype') != '/Type0':
        return None
    if obj.get('/Encoding') != '/Identity-H':
        raise ValueError('Unexpected generated font encoding')
    descendant = obj['/DescendantFonts'][0].get_object()
    if descendant.get('/CIDToGIDMap', '/Identity') != '/Identity':
        raise ValueError('Unexpected generated CIDToGIDMap')
    cmap = obj['/ToUnicode'].get_data()
    data = descendant['/FontDescriptor']['/FontFile2'].get_data()
    return name, cmap, hashlib.sha256(data).digest()


def validate_serialized(target, families, aliases, expected):
    """Reopen the PDF on disk; reject a lost or restored plaintext mapping."""
    with open(target, 'rb') as f:
        reader = PdfReader(f, strict=True)
        # Clone the reachable document graph rather than auditing stale objects.
        reopened = PdfWriter(clone_from=reader)
        found = set()
        allowed = {ord(c) for c in aliases.values()} | {32, 160}
        for obj in reopened._objects:
            signature = generated_signature(obj, families)
            if signature is None:
                continue
            name, cmap, _ = signature
            if signature not in expected or remap_cmap(cmap, aliases) != cmap:
                raise ValueError(f'Serialized generated font mapping changed: {name}')
            descendant = obj['/DescendantFonts'][0].get_object()
            data = descendant['/FontDescriptor']['/FontFile2'].get_data()
            with TTFont(io.BytesIO(data)) as ttf:
                if not ttf['cmap'].tables or any(
                    not table.isUnicode() or any(cp not in allowed for cp in table.cmap)
                    for table in ttf['cmap'].tables
                ):
                    raise ValueError(f'Plaintext font cmap survived serialization: {name}')
            found.add(name)
        if found != set(families):
            raise ValueError(f'Serialized generated font set mismatch: {found}')
        if reader.trailer['/Root'].get('/Metadata') or reader.trailer['/Root'].get('/StructTreeRoot'):
            raise ValueError('Unexpected metadata or structure tree survived alias processing')


def rewrite(source, target, families, aliases):
    writer = PdfWriter(clone_from=PdfReader(source, strict=True))
    found, maps, files = set(), set(), set()
    # pypdf 5.9 object list includes inherited and Form XObject font resources.
    for obj in list(writer._objects):
        if not isinstance(obj, DictionaryObject) or obj.get('/Type') != '/Font':
            continue
        name = str(obj.get('/BaseFont', '')).lstrip('/').split('+')[-1]
        if name not in families or obj.get('/Subtype') != '/Type0':
            continue
        if obj.get('/Encoding') != '/Identity-H':
            raise ValueError('Unexpected generated font encoding')
        cmap = obj['/ToUnicode']
        key = cmap.indirect_reference.idnum
        if key not in maps:
            cmap.set_data(remap_cmap(cmap.get_data(), aliases))
            maps.add(key)
        descendant = obj['/DescendantFonts'][0].get_object()
        if descendant.get('/CIDToGIDMap', '/Identity') != '/Identity':
            raise ValueError('Unexpected generated CIDToGIDMap')
        fontfile = descendant['/FontDescriptor']['/FontFile2']
        key = fontfile.indirect_reference.idnum
        if key not in files:
            data = strip_font_cmap(fontfile.get_data(), aliases)
            fontfile.set_data(data)
            fontfile[NameObject('/Length1')] = NumberObject(len(data))
            files.add(key)
        found.add(name)
    if found != set(families):
        raise ValueError(f'Generated font set mismatch: {found}')
    # Common alternate text sources; keep link targets and page destinations.
    root = writer.root_object
    for key in ('/StructTreeRoot', '/Metadata'):
        root.pop(NameObject(key), None)
    if '/AcroForm' in root or '/EmbeddedFiles' in root.get('/Names', DictionaryObject()).get_object():
        raise ValueError('Forms and embedded files are unsupported in alias mode')
    writer.metadata = {}
    outline_counter = 0
    for obj in list(writer._objects):
        if not isinstance(obj, DictionaryObject):
            continue
        strip_properties(obj)
        if '/Title' in obj and ('/Parent' in obj or '/Dest' in obj):
            outline_counter += 1
            obj[NameObject('/Title')] = TextStringObject(f'Section {outline_counter}')
        if obj.get('/Type') == '/Annot' or '/Subtype' in obj and '/Rect' in obj:
            for key in ('/Contents', '/T', '/Subj', '/RC'):
                obj.pop(NameObject(key), None)
        if isinstance(obj, StreamObject) and obj.get('/Subtype') == '/Form':
            strip_content(obj, writer)
    for page in writer.pages:
        if '/Contents' in page:
            refs = page['/Contents']
            for ref in refs if isinstance(refs, ArrayObject) else [refs]:
                strip_content(ref.get_object(), writer)
    writer.compress_identical_objects(remove_identicals=False, remove_orphans=True)
    expected = set()
    for obj in writer._objects:
        signature = generated_signature(obj, families)
        if signature is not None:
            expected.add(signature)
    with open(target, 'wb') as out:
        writer.write(out)
    validate_serialized(target, families, aliases, expected)


if __name__ == '__main__':
    source, target, mapping, *families = sys.argv[1:]
    with open(mapping, encoding='ascii') as f:
        aliases = {chr(int(a,16)):chr(int(b,16)) for a,b in (line.split() for line in f)}
    rewrite(source, target, families, aliases)
