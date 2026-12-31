"""Two independent JSON-lines endpoints. No hardware access."""
import json
import sys

role = sys.argv[1]
assert role in ("sensor", "simulator")
writable = role == "simulator"
name = "motor_rpm" if writable else "wheel_rpm"
channel = {
    "name": name, "native_type": "i64", "revision": 1, "writable": writable,
    "meaning": {"quantity": "rotation_speed", "unit": "rpm", "basis": "documentation"},
}


route = {
    "name": "route", "revision": 1,
    "input": {"object": {
        "label": "text", "reverse": "bool", "rpm": "integer",
        "points": {"list": {"object": {"x": "number", "y": "number"}}},
    }},
    "output": {"object": {"label": "text", "motor_rpm": "integer", "count": "integer"}},
}
route_preview = {
    **route,
    "name": "preview_route",
    "output": route["input"],
}
route_target = {
    "meaning": "demo.navigation.route",
    "command": route_preview,
    "input": {"object": {
        "label": {"meaning": "route_label", "type": "text"},
        "reverse": {"meaning": "reverse", "type": "bool"},
        "rpm": {"meaning": "motor_speed_rpm", "type": "integer"},
        "points": {
            "meaning": "waypoints",
            "type": {"list": {"object": {
                axis: {
                    "meaning": axis,
                    "type": {"length": {"unit": "metre", "frame": "demo.hall_a"}},
                }
                for axis in ("x", "y")
            }}},
        },
    }},
}


def valid_route(args):
    return (isinstance(args, dict) and args.keys() == route["input"]["object"].keys()
            and type(args["rpm"]) is int and 0 <= args["rpm"] <= 60
            and type(args["reverse"]) is bool
            and isinstance(args["label"], str) and 0 < len(args["label"]) <= 64
            and isinstance(args["points"], list) and 1 <= len(args["points"]) <= 32
            and all(isinstance(p, dict) and p.keys() == {"x", "y"}
                    and all(type(v) in (float, int) and -100 <= v <= 100 for v in p.values())
                    for p in args["points"]))


def handle(request, state):
    op = request.get("op")
    if op == "describe_structured":
        return {"structured": {"sources": [], "targets": [route_target] if writable else []}}, state
    if op == "commands":
        return {"commands": [route, route_preview] if writable else []}, state
    if op == "call":
        args = request.get("args")
        execute = request.get("execute")
        command = request.get("command")
        if (not writable or command not in (route, route_preview)
                or type(execute) is not bool or not valid_route(args)):
            return {"error": "invalid route"}, state
        if command == route_preview:
            if execute:
                return {"error": "preview only"}, state
            waypoints = [(point["x"], point["y"]) for point in args["points"]]
            interpreted = {
                "points": [{"x": x, "y": y} for x, y in waypoints],
                "label": args["label"], "reverse": args["reverse"], "rpm": args["rpm"],
            }
            return {"result": {"executed": False, "value": interpreted}}, state
        rpm = -args["rpm"] if args["reverse"] else args["rpm"]
        value = {"label": args["label"], "motor_rpm": rpm, "count": len(args["points"])}
        return {"result": {"executed": execute, "value": value}}, rpm if execute else state
    if op == "describe":
        return {"channels": [channel]}, state
    if op == "read" and request.get("name") == name:
        if not writable:
            state = state % 60 + 10
        return {"value": state}, state
    value = request.get("value")
    if (writable and op in ("preview", "deliver")
            and request.get("channel") == channel
            and type(value) is int and 0 <= value <= 60):
        effect = {"name": name, "before": state, "after": value}
        return {"effect": effect}, value if op == "deliver" else state
    return {"error": "rejected"}, state


def serve_http(port):
    from http.server import BaseHTTPRequestHandler, HTTPServer
    from uuid import uuid4

    instance = uuid4().hex
    state = 0

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            nonlocal state
            if self.path != "/autoapi":
                return self.send_error(404)
            length = self.headers.get("Content-Length", "")
            if not length.isdecimal() or not 0 < int(length) < 4096:
                return self.send_error(400)
            try:
                request = json.loads(self.rfile.read(int(length)))
            except ValueError:
                return self.send_error(400)
            if not isinstance(request, dict):
                return self.send_error(400)
            expected = self.headers.get("X-AutoAPI-Instance")
            if expected != instance and not (
                expected is None and request.get("op") in ("describe", "commands", "describe_structured")
            ):
                return self.send_error(409)
            reply, state = handle(request, state)
            body = json.dumps(reply).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("X-AutoAPI-Instance", instance)
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer(("127.0.0.1", port), Handler) as server:
        print(f"http://127.0.0.1:{server.server_port}/autoapi", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[2] == "--http":
        serve_http(int(sys.argv[3]))
    else:
        state = 0
        for line in sys.stdin:
            reply, state = handle(json.loads(line), state)
            print(json.dumps(reply), flush=True)
