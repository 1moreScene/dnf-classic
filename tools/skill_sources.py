"""沿 crate 入口、mod 和 include! 追踪技能源码的用途，不依赖文件名或缩进。"""
from itertools import pairwise
from pathlib import Path
import os
import re
import tomllib

# 每一位表示该段能否用于对应目标。未知平台条件同时保留成立和不成立两种可能。
GAME, TOOL, TEST = 1, 2, 4
ALL = GAME | TOOL | TEST
# 先遮住字符串与注释，避免文字中的括号、调用和伪模块改变后续语句的归属。
_LITERAL = re.compile(r"""//[^\n]*|/\*|(?:br|cr|r)(\#*)"(?s:.*?)"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\\n])'""", re.S)
_ATTR = re.compile(r'(?:#\s*\[[^\]]*\]\s*)+')
_DECL = re.compile(r'\b(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*([;{])|\binclude!\s*\(')
_VISIBILITY = re.compile(r'(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(\w+)')
_MARK = re.compile(r'[()[\]{};,]')


def mask(text):
    """保留行号及字符偏移，嵌套块注释按层闭合。"""
    parts, start = [], 0
    while token := _LITERAL.search(text, start):
        end = token.end()
        if token[0] == '/*':
            depth = 1
            for m in re.compile(r'/\*|\*/').finditer(text, end):
                depth += 1 if m[0] == '/*' else -1
                if depth == 0:
                    end = m.end()
                    break
            if depth:
                raise ValueError('Rust 块注释未闭合')
        parts.extend((text[start:token.start()], re.sub(r'[^\n]+', lambda m: ' ' * len(m[0]), text[token.start():end])))
        start = end
    return ''.join([*parts, text[start:]])


def cfg(expression):
    """按 all、any、not 分别求可能成立与可能不成立的目标，识别 test 和 probe。"""
    tokens = iter(re.findall(r'\w+\s*=\s*"[^"]*"|\w+|[()]', expression))

    def evaluate(token):
        """解析单个配置谓词及其子项。"""
        if token == 'test':
            return TEST, TOOL | GAME
        if re.fullmatch(r'feature\s*=\s*"probe"', token):
            return TOOL | TEST, GAME | TEST
        if token not in ('all', 'any', 'not'):
            return ALL, ALL
        if next(tokens) != '(':
            raise ValueError(expression)
        if token == 'not':
            yes, no = evaluate(next(tokens))
            if next(tokens) != ')':
                raise ValueError(expression)
            return no, yes
        yes, no = (ALL, 0) if token == 'all' else (0, ALL)
        while (child := next(tokens)) != ')':
            a, b = evaluate(child)
            if token == 'all':
                yes, no = yes & a, no | b
            else:
                yes, no = yes | a, no & b
        return yes, no

    return evaluate(next(tokens))[0]


def end_of(code, start):
    """按平衡括号识别项、语句、结构字段与 match 分支的边界，忽略闭包内的分隔符。"""
    first = _VISIBILITY.match(code, start)
    item = first and first[1] in ('fn', 'impl', 'enum', 'struct', 'trait', 'mod', 'macro_rules')
    depth = 0
    for m in _MARK.finditer(code, start):
        if m[0] in '([{':
            depth += 1
        elif m[0] in ')]}':
            depth -= 1
            if depth < 0 or (not depth and m[0] == '}'):
                return m.end()
        elif not depth and (m[0] == ';' or not item):
            return m.end()
    return len(code)


class Source:
    """每个物理文件保留业务、工具和仅测试区间，多个挂载点合并可达目标。"""

    def __init__(self, path):
        """提取属性的作用范围和 Rust 载入路径，保留原始代码的行号。"""
        raw = path.read_text()
        self.code = code = mask(raw)
        self.targets = 0
        self.ranges = []
        self.edges = []
        paths = {}
        for attr in _ATTR.finditer(code):
            targets = ALL
            for m in re.compile(r'#\s*\[\s*(\w+)([^\]]*)\]').finditer(code, attr.start(), attr.end()):
                value = raw[m.start(2):m.end(2)].strip()
                if m[1] == 'path':
                    paths[attr.end()] = re.fullmatch(r'=\s*"([^"]+)"', value)[1]
                elif m[1] == 'cfg':
                    targets &= cfg(value[1:-1])
                elif m[1] == 'test':
                    targets &= TEST
            if targets != ALL:
                self.ranges.append((attr.start(), end_of(code, attr.end()), targets))
        # 命令行的编排代码与同文件内角色、城镇的实际更新函数分开统计。
        for entry in re.finditer(r'\bfn\s+run_cli\s*\(', code):
            self.ranges.append((entry.start(), end_of(code, entry.start()), TOOL | TEST))
        parents = []
        for decl in _DECL.finditer(code):
            while parents and decl.start() >= parents[-1][0]:
                parents.pop()
            stack = tuple(p[1] for p in parents)
            explicit = paths.get(decl.start())
            if decl[2] == '{':
                parents.append((end_of(code, decl.start()), explicit or decl[1]))
                continue
            if not decl[1]:
                body = raw[decl.end():end_of(code, decl.start())]
                literals = re.findall(r'"([^"]*)"', body)
                if not literals or not literals[-1].endswith('.rs'):
                    raise ValueError(f'无法定位 include! {path} {body}')
                if literals[0] == 'CARGO_MANIFEST_DIR':
                    package = next(p for p in path.parents if (p / 'Cargo.toml').is_file())
                    explicit = package / ''.join(literals[1:]).lstrip('/')
                else:
                    explicit = ''.join(literals)
                stack = ()
            allowed = self.scope(decl.start())
            if decl[1] in ('action_test', 'hit_test'):
                allowed &= TOOL | TEST
            self.edges.append((decl[1], explicit, stack, allowed))

    def scope(self, offset):
        """父模块、内部模块与最内层项的条件需要同时成立。"""
        allowed = ALL
        for start, end, targets in self.ranges:
            if start <= offset < end:
                allowed &= targets
        return allowed

    def parts(self):
        """输出用途、起始行和过滤了注释、字面量的源代码片段。"""
        points = {0, len(self.code)}
        for start, end, _ in self.ranges:
            points.update((start, end))
        line = 1
        for start, end in pairwise(sorted(points)):
            allowed = self.targets & self.scope(start)
            chunk = self.code[start:end]
            if allowed:
                yield ('业务' if allowed & GAME else '工具' if allowed & TOOL else '测试'), line, chunk
            line += chunk.count('\n')

    def business(self):
        """只提供实际可从游戏入口到达的代码，排除测试和诊断代码。"""
        return '\n'.join(code for role, _, code in self.parts() if role == '业务')


def sources(root, packages=None, examples=False):
    """从库、程序或示例入口追踪模块。未注册的旧文件不参与技能调用统计。"""
    result, pending = {}, []
    for package in sorted((root / 'crates').iterdir()):
        if packages and package.name not in packages:
            continue
        entries = {package / 'src/lib.rs', package / 'src/main.rs'}
        manifest = package / 'Cargo.toml'
        if manifest.is_file():
            config = tomllib.loads(manifest.read_text())
            for target in (config.get('lib', {}), *config.get('bin', [])):
                if 'path' in target:
                    entries.add(package / target['path'])
        for path in sorted(entries):
            if path.is_file():
                pending.append((path, path.parent, TOOL | TEST if package.name == 'tools' else ALL))
        if examples:
            for pattern in ('*.rs', '*/main.rs'):
                for path in (package / 'examples').glob(pattern):
                    pending.append((path, path.parent, TOOL | TEST))
    while pending:
        path, base, allowed = pending.pop()
        if not path.is_relative_to(root):
            raise ValueError(f'模块超出项目目录 {path}')
        if path not in result:
            result[path] = Source(path)
        unit = result[path]
        if not allowed & ~unit.targets:
            continue
        unit.targets |= allowed
        for name, explicit, stack, scope in unit.edges:
            targets = allowed & scope
            if not targets:
                continue
            directory = base.joinpath(*stack)
            if explicit:
                child = Path(os.path.normpath((directory if stack else path.parent) / explicit))
                folder = child.parent
            else:
                folder = directory / name
                child = directory / (name + '.rs')
                if not child.is_file():
                    child = folder / 'mod.rs'
            pending.append((child, folder, targets))
    return result
