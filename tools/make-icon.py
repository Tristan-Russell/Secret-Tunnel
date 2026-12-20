# Rebuild assets/icon.ico from the SLIME sprite in src/sprites.rs.
# Needs ImageMagick. Run: python3 tools/make-icon.py src/sprites.rs assets/icon.ico
import re, sys, subprocess, os
src = open(sys.argv[1]).read()
rows = re.search(r'pub const SLIME: Sprite = &\[(.*?)\];', src, re.S).group(1)
rows = re.findall(r'"([^"]+)"', rows)
def rgb(v): return ((v>>16)&255, (v>>8)&255, v&255)
pal = {'k': rgb(0x24182b), 'W': rgb(0xfffaf0), 'p': rgb(0xff8fa8),
       'l': rgb(0x1c6446), 'L': rgb(0x38b874), 'j': rgb(0x86eeb2), 'J': rgb(0xe8fff2)}
w, h = len(rows[0]), len(rows)
size = 16  # pad to square
out = sys.argv[2]
ppm = []
for y in range(size):
    yy = y - (size - h) // 2
    for x in range(size):
        c = rows[yy][x] if 0 <= yy < h and x < w else '.'
        ppm.append(pal.get(c, None))
# write RGBA via PAM
with open('/tmp/slime.pam', 'wb') as f:
    f.write(f"P7\nWIDTH {size}\nHEIGHT {size}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n".encode())
    for c in ppm:
        f.write(bytes((c or (0,0,0)) + ((255,) if c else (0,))))
sizes = [16, 32, 48, 64, 128, 256]
files = []
for s in sizes:
    fn = f'/tmp/slime-{s}.png'
    subprocess.run(['convert', '/tmp/slime.pam', '-filter', 'point', '-resize', f'{s}x{s}', fn], check=True)
    files.append(fn)
subprocess.run(['convert', *files, out], check=True)
print("wrote", out)
