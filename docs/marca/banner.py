import sys, os, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pc import PC
from diseno import mascota, fondo_azulejos, ORO, AZUL_CLARO
w = sys.argv[1]
pc = PC(w)
# Banner / vista previa social 1280x640.
pc.call("doc.new", {"width": 1280, "height": 640, "background": "transparent"})
fondo_azulejos(pc, 1280, 640)
mascota(pc, 300, 330, 0.56)
t = pc.run("type.create", x=560, y=300, text="Axolot", font="Inter", size=150, color="#F8FAFF")
pc.run("type.setStyle", layer=t["layer"], weight=700, tracking=-20)
t2 = pc.run("type.create", x=566, y=372, text="PS5 & PS4 Remote Play, written in Rust", font="Inter", size=36, color=AZUL_CLARO)
pc.run("type.setStyle", layer=t2["layer"], weight=500)
t3 = pc.run("type.create", x=566, y=424, text="capture card  ·  clips  ·  live streaming  ·  Discord", font="Inter", size=28, color="#BFD3F5")
pc.run("type.setStyle", layer=t3["layer"], weight=400)
p = pc.run("shape.create", kind="roundedRect", rect=[566, 470, 330, 52], radii=26, fill=ORO, name="pastilla")
t4 = pc.run("type.create", x=590, y=506, text="Windows  ·  open source", font="Inter", size=24, color="#0B1736")
pc.run("type.setStyle", layer=t4["layer"], weight=700)
print(json.dumps(pc.run("type.info", layer=t["layer"]))[:300])
pc.call("doc.save", {"path": os.path.join(w, "banner-1280x640.png")})
pc.close()
print("ok")
