# GitHub de mentira para probar la actualización automática sin salir del equipo: publica una
# "versión" con su ejecutable y sus sumas, y apunta qué peticiones llegan con credencial.
# Uso: python fake_github.py <puerto> <etiqueta> <ejecutable> <registro> [bad]
import hashlib
import json
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, tag, exe_path, log_path = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
bad = len(sys.argv) > 5 and sys.argv[5] == "bad"
exe = open(exe_path, "rb").read()
# Con "bad", las sumas publicadas no son las del ejecutable: la instalación tiene que negarse.
sums = (hashlib.sha256(b"otra cosa" if bad else exe).hexdigest() + "  LightDesktop.exe\n").encode()
base = f"http://127.0.0.1:{port}"
repo = "/repos/Anoth3rHellsing/Light_Desktop/releases"
log = open(log_path, "a", encoding="utf-8")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, code, body=b"", headers=()):
        self.send_response(code)
        for key, value in headers:
            self.send_header(key, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        # Solo si venía credencial, nunca cuál.
        log.write(f"{self.path} auth={'Authorization' in self.headers}\n")
        log.flush()
        if self.path == f"{repo}/latest":
            assets = [
                {"name": "LightDesktop.exe", "url": f"{base}{repo}/assets/1", "size": len(exe)},
                {"name": "SHA256SUMS.txt", "url": f"{base}{repo}/assets/2", "size": len(sums)},
            ]
            self.send(200, json.dumps({"tag_name": tag, "assets": assets}).encode())
        # Como GitHub: la API redirige al almacén, que es otro sitio y no lleva credencial.
        elif self.path == f"{repo}/assets/1":
            self.send(302, headers=[("Location", f"{base}/blob/exe")])
        elif self.path == f"{repo}/assets/2":
            self.send(302, headers=[("Location", f"{base}/blob/sums")])
        elif self.path == "/blob/exe":
            self.send(200, exe)
        elif self.path == "/blob/sums":
            self.send(200, sums)
        else:
            self.send(404)


HTTPServer(("127.0.0.1", port), Handler).serve_forever()
