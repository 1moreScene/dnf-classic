"""城镇与副本共用的宽屏过场像素参照。"""
from reference_npk import ROOT, decode_pixels, filename_key, parse_img, read_index, resolve
from viewport import HEIGHT, INSET, UI_WIDTH, WIDTH


def extend_picture(canvas, path, index):
    """独立读取扩绘层。原图已居中绘入宽屏缓冲，保留四角、画芯及未覆盖的像素。"""
    archive = ROOT / 'dnf-client/native/wide-cutscene.npk'
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    name = path.lower().removeprefix('sprite/')
    with archive.open('rb') as stream:
        entry, = [e for e in read_index(stream, archive.stat().st_size, key)
                  if e['path'] == 'sprite/' + name]
        stream.seek(entry['offset'])
        body = stream.read(entry['bytes'])
    image = parse_img(body)
    _, frame = resolve(image, index)
    _, overlay = decode_pixels(body, image, index)
    assert frame['color'] == 16 and len(canvas) == WIDTH * HEIGHT * 3
    rim = (HEIGHT - frame['height']) // 2
    assert rim == 24
    # 上下框两端各 176 列保留装饰，中间按像素中心重采样木纹。
    end = 176
    center = WIDTH - end * 2
    samples = [end + (2*x+1)*(UI_WIDTH-2*end)//(2*center) for x in range(center)]
    crop = (frame['width'] - (WIDTH - 2*rim)) // 2
    for y in range(HEIGHT):
        start = y * WIDTH * 3
        row = canvas[start + INSET*3:start + (INSET+UI_WIDTH)*3]
        if y < rim or y >= HEIGHT-rim:
            wood = b''.join(row[3*x:3*x+3] for x in samples)
            canvas[start:start+3*WIDTH] = row[:3*end] + wood + row[-3*end:]
        else:
            canvas[start:start+3*rim] = row[:3*rim]
            canvas[start+3*(WIDTH-rim):start+3*WIDTH] = row[-3*rim:]
            base = ((y-rim)*frame['width'] + crop) * 4
            for x in range(rim, WIDTH-rim):
                at = base + (x-rim) * 4
                if overlay[at+3]:
                    assert overlay[at+3] == 255
                    canvas[start+3*x:start+3*x+3] = overlay[at:at+3][::-1]
