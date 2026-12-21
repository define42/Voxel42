"""Bundle the built web client as a single offline HTML file using Python 3."""
from base64 import b64encode
from pathlib import Path

root = Path(__file__).resolve().parents[1]
web = root / "web"


def url(path, mime):
    content = (web / path).read_bytes()
    dependency = {"room.js": "wire.js", "sound.js": "voices.js"}.get(path)
    if dependency:
        module = url(dependency, "text/javascript")
        content = replace_once(content.decode(), f'"./{dependency}"', f'"{module}"').encode()
    payload = b64encode(content).decode("ascii")
    return f"data:{mime};base64,{payload}"


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"Expected one occurrence of {old!r}")
    return text.replace(old, new)


page = (web / "index.html").read_text(encoding="utf-8")
page = page.replace("./mark.svg", url("mark.svg", "image/svg+xml"))
css = (web / "style.css").read_text(encoding="utf-8")
page = replace_once(page, '<link rel="stylesheet" href="./style.css">', f"<style>{css}</style>")

script = (web / "main.js").read_text(encoding="utf-8")
for module in ("pkg/voxel42.js", "hud.js", "combat.js", "save.js", "sound.js", "room.js"):
    script = replace_once(script, f'"./{module}"', '"' + url(module, "text/javascript") + '"')
wasm = url("pkg/voxel42_bg.wasm", "application/wasm")
script = replace_once(script, "await init();", f'await init({{ module_or_path: "{wasm}" }});')
page = replace_once(page, '<script type="module" src="./main.js"></script>',
                    f'<script type="module">{script}</script>')
output = root / "dist" / "Voxel42.html"
output.parent.mkdir(exist_ok=True)
output.write_text(page, encoding="utf-8")
print(output)
