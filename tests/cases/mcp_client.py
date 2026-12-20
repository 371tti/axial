"""Exercise the MCP wire protocol against this test's private Axial."""

import base64
import json
from subprocess import PIPE


class Mcp:
    def __init__(self, axial, *args):
        axial.wait_until((axial.runtime / "axial-views.sock").is_socket)
        self.server = axial.launch(axial.bin_dir / "axial-mcp", *args,
                                   stdin=PIPE, stdout=PIPE, text=True)
        self.serial = 0
        self.rpc("initialize", protocolVersion="2025-06-18", capabilities={},
                 clientInfo={"name": "axial-test", "version": "1"})
        self.send({"method": "notifications/initialized"})

    def send(self, message):
        print(json.dumps({"jsonrpc": "2.0", **message}), file=self.server.stdin, flush=True)

    def rpc(self, method, **params):
        self.serial += 1
        self.send({"id": self.serial, "method": method, "params": params})
        for line in self.server.stdout:
            reply = json.loads(line)
            if "id" in reply:
                assert reply["id"] == self.serial and "result" in reply, reply.get("error")
                return reply["result"]
        raise RuntimeError("MCP connection closed")

    def call(self, name, *, reject=False, **args):
        result = self.rpc("tools/call", name=name, arguments=args)
        data = result.get("structuredContent", {})
        assert result.get("isError", False) == reject, (name, data)
        for item in result["content"]:
            if item["type"] == "image":
                data["png"] = base64.b64decode(item["data"], validate=True)
        return data

    def close(self):
        self.server.stdin.close()
        assert self.server.wait(timeout=3) == 0
        self.server.stdout.close()
