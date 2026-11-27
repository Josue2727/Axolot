import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pc import PC
from diseno import azulejo, ajolote, mascota
w = sys.argv[1]
pc = PC(w)
pc.call("doc.new", {"width": 1024, "height": 1024, "background": "transparent"})
azulejo(pc, 60, 60, 904, 210)
ajolote(pc, 512, 560, 1.0)
pc.call("doc.save", {"path": os.path.join(w, "axolot-1024.png")})
pc.call("doc.close", {})
pc.call("doc.new", {"width": 1024, "height": 1024, "background": "transparent"})
mascota(pc, 512, 512, 1.0)
pc.call("doc.save", {"path": os.path.join(w, "mascota-1024.png")})
pc.close()
print("ok")
