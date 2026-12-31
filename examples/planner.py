"""A JSON Lines source of routes in millimetres in the demo hall."""
import json
import sys

route_source = {
    "name": "planned_route",
    "revision": 1,
    "meaning": "demo.navigation.route",
    "output": {"object": {
        "route_name": {"meaning": "route_label", "type": "text"},
        "waypoints_mm": {
            "meaning": "waypoints",
            "type": {"list": {"object": {
                f"{axis}_mm": {
                    "meaning": axis,
                    "type": {"length": {"unit": "millimetre", "frame": "demo.hall_a"}},
                }
                for axis in ("x", "y")
            }}},
        },
    }},
}

routes = [
    [(1500, 250), (3000, 2000)],
    [(-250, 750), (1100, 3200)],
    [(125, -375), (2200, 900)],
]


def handle(request, index):
    op = request.get("op")
    if op == "describe_structured":
        return {"structured": {"sources": [route_source], "targets": []}}, index
    if (op == "read_structured" and request.get("name") == route_source["name"]
            and request.get("revision") == route_source["revision"]):
        points = routes[index % len(routes)]
        value = {
            "route_name": f"Halle A / Route {index + 1}",
            "waypoints_mm": [{"x_mm": x, "y_mm": y} for x, y in points],
        }
        return {"structured_value": value}, index + 1
    return {"error": "unknown structured source or revision"}, index


if __name__ == "__main__":
    index = 0
    for line in sys.stdin:
        reply, index = handle(json.loads(line), index)
        print(json.dumps(reply), flush=True)
