"""在指定新路径生成默认桌面版的 macOS、Windows 或文档图标。"""

import sys
from io import BytesIO

from PIL import Image, ImageDraw, ImageFilter


# 与终端标志相同的 24 × 24 坐标。两项表示顶点，六项表示三次贝塞尔的两个控制点和终点。
WINGS = (
    ("#B7A6FF", (
        (0.5, 6.4),
        (3.4, 6.4, 5.6, 7.4, 7.9, 7.2),
        (8, 5.6, 8.5, 4.1, 9.3, 3.2),
        (9.9, 6.1),
        (12.8, 10.4),
        (8.8, 16.4),
        (7.7, 14.4, 5.1, 13.1, 3.8, 12.5),
    )),
    ("#59DBB1", (
        (11.3, 5.8),
        (12.8, 5.5, 13, 4.1, 13.6, 2.6),
        (14.4, 3.5, 15, 5.1, 15.4, 6.4),
        (18.6, 5.8, 20.6, 3.4, 23.5, 3.2),
        (19.8, 11.2),
        (15.8, 13.1, 13.1, 14.2, 12.8, 16.4),
        (12.5, 18.9, 14.6, 21, 17.6, 22.6),
        (13.7, 21.9, 11, 19.8, 10.5, 16.4),
        (14.5, 10.4),
    )),
)


def contour(nodes):
    points = []
    for node in nodes:
        if len(node) == 2:
            points.append(node)
            continue
        x0, y0 = points[-1]
        x1, y1, x2, y2, x3, y3 = node
        for step in range(1, 65):
            t = step / 64
            u = 1 - t
            points.append((
                u**3 * x0 + 3 * u**2 * t * x1 + 3 * u * t**2 * x2 + t**3 * x3,
                u**3 * y0 + 3 * u**2 * t * y1 + 3 * u * t**2 * y2 + t**3 * y3,
            ))
    return points


def artwork():
    # 824 点的深墨底板，四角由同一段连续曲线旋转得到。
    scale = 3
    image = Image.new("RGBA", (1024 * scale, 1024 * scale))
    corner = contour((
        (665, 100),
        (750, 100, 790, 100, 832, 123),
        (862, 139, 885, 162, 901, 192),
        (924, 234, 924, 274, 924, 359),
    ))
    plate = []
    for _ in range(4):
        plate.extend((x * scale, y * scale) for x, y in corner)
        corner = [(1024 - y, x) for x, y in corner]

    shadow = Image.new("L", image.size)
    ImageDraw.Draw(shadow).polygon([(x, y + 12 * scale) for x, y in plate], fill=64)
    image.putalpha(shadow.filter(ImageFilter.GaussianBlur(15 * scale)))
    draw = ImageDraw.Draw(image)
    draw.polygon(plate, fill="#171824")
    # 细长的尾鳍使图案重心偏上，整体下移 16 点。
    for color, wing in WINGS:
        points = [((152 + 30 * x) * scale, (168 + 30 * y) * scale) for x, y in contour(wing)]
        draw.polygon(points, fill=color)
    return image.resize((1024, 1024), Image.Resampling.LANCZOS)


def main():
    formats = {"icns": "ICNS", "ico": "ICO", "png": "PNG"}
    extension = sys.argv[1].lower().rsplit(".", 1)[-1] if len(sys.argv) == 2 else ""
    if extension not in formats:
        raise SystemExit("用法：python3 scripts/generate_wings.py <新图标.icns|.ico|.png>")
    try:
        # 先在内存中完成所有尺寸的编码，仅在成功后独占创建目标文件。
        data = BytesIO()
        image = artwork()
        options = {}
        if extension == "ico":
            options["sizes"] = [(n, n) for n in (16, 24, 32, 48, 64, 128, 256)]
        elif extension == "png":
            image = image.resize((128, 128), Image.Resampling.LANCZOS)
        image.save(data, format=formats[extension], **options)
        with open(sys.argv[1], "xb") as target:
            target.write(data.getbuffer())
    except FileExistsError:
        raise SystemExit("目标文件已存在，未覆盖。") from None
    except OSError:
        raise SystemExit("无法生成图标，请检查目标目录和写入权限。") from None


if __name__ == "__main__":
    main()
