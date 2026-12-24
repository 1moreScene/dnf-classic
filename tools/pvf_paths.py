"""B33BB0 的资源目录正规化，供离线引用检查复用；运行时对应 dnf_pvf::passive_object::relative。"""
ASCII_LOWER = str.maketrans('ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz')


def relative(owner, name):
    """先拼接来源目录，再折叠空目录、点和父目录；开头的斜杠不会替换已有目录。"""
    if not name or '/' not in owner:
        raise ValueError('empty resource or owner without directory')
    joined = owner.rsplit('/', 1)[0] + '/' + name.replace('\\', '/')
    parts = []
    for part in joined.split('/'):
        if part in ('', '.'):
            continue
        if part == '..':
            if not parts:
                raise ValueError('path leaves PVF')
            parts.pop()
        else:
            parts.append(part)
    return '/'.join(parts).translate(ASCII_LOWER)
