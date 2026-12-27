#!/usr/bin/env python3
"""Makes the map screen's coastline from OpenStreetMap land polygons.

Run this on the PC. It needs ogr2ogr (GDAL) and the Python package shapely.
First download "land-polygons-split-4326.zip" (about 930 MB) from
https://osmdata.openstreetmap.de/data/land-polygons.html, then:

    scripts/make-map.py --land map-data/land-polygons-split-4326.zip --width-km 20

The map is centred on the home position in config.toml, moved by --east-km and
--north-km. Its height follows from the shape of the screen.

The result reveals where you live. map.json and map-data/ are gitignored.
"""

import argparse
import json
import math
import subprocess
import tempfile
import tomllib
from pathlib import Path

import shapely
from shapely.geometry import box, shape

ROOT = Path(__file__).resolve().parent.parent
# These match src/render/map.rs: the screen without its bottom strip.
WIDTH_PX, HEIGHT_PX = 480, 774
KM_PER_DEGREE = 111.32
ATTRIBUTION = "© OpenStreetMap contributors"


def read_land(source, area):
    """The land polygons that touch the area."""
    if source.suffix == ".zip":
        source = f"/vsizip/{source.resolve()}/{source.stem}/land_polygons.shp"
    with tempfile.TemporaryDirectory() as folder:
        found = Path(folder) / "land.geojson"
        bounds = [str(v) for v in area.bounds]
        command = ["ogr2ogr", "-f", "GeoJSON", str(found), str(source), "-spat", *bounds]
        subprocess.run(command, check=True)
        features = json.loads(found.read_text())["features"]
    return [shapely.make_valid(shape(f["geometry"])) for f in features]


def polygons(geometry):
    """Only the areas, without any stray lines and points."""
    parts = shapely.get_parts(geometry)
    if any(part.geom_type == "GeometryCollection" for part in parts):
        return [p for part in parts for p in polygons(part)]
    return [part for part in parts if part.geom_type == "Polygon"]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--land", type=Path, required=True, help="land polygons (.zip or .shp)")
    parser.add_argument("--width-km", type=float, required=True, help="left edge to right edge")
    parser.add_argument("--east-km", type=float, default=0, help="move the centre from home")
    parser.add_argument("--north-km", type=float, default=0, help="move the centre from home")
    parser.add_argument("--config", type=Path, default=ROOT / "config.toml")
    parser.add_argument("--output", type=Path, default=ROOT / "map.json")
    args = parser.parse_args()
    if not 0.1 <= args.width_km <= 1000:
        parser.error("--width-km must be between 0.1 and 1000")

    home = tomllib.loads(args.config.read_text())["home"]
    lat = home["lat"] + args.north_km / KM_PER_DEGREE
    squash = math.cos(math.radians(lat))
    lon = home["lon"] + args.east_km / KM_PER_DEGREE / squash

    # Slightly bigger than the screen, so that the cut edges are out of sight.
    half_x = args.width_km / 2 * 1.05 / KM_PER_DEGREE / squash
    half_y = args.width_km / 2 * 1.05 / KM_PER_DEGREE * HEIGHT_PX / WIDTH_PX
    area = box(lon - half_x, lat - half_y, lon + half_x, lat + half_y)
    land = shapely.union_all([part.intersection(area) for part in read_land(args.land, area)])

    # Leave out detail too small to see. Work in pixels, so that it is the same
    # in both directions.
    scale_y = WIDTH_PX / args.width_km * KM_PER_DEGREE
    scale = [scale_y * squash, scale_y]
    land = shapely.transform(land, lambda points: points * scale)
    land = polygons(land.simplify(0.4))
    big_enough = lambda ring: shapely.Polygon(ring).area >= 4
    unscale = lambda x, y: [round(x / scale[0], 5), round(y / scale[1], 5)]
    rings = [
        [[unscale(*p) for p in r.coords] for r in (area.exterior, *area.interiors) if big_enough(r)]
        for area in land
        if big_enough(area.exterior)
    ]

    centre = {"lat": round(lat, 5), "lon": round(lon, 5)}
    result = {
        "attribution": ATTRIBUTION,
        "centre": centre,
        "width_km": args.width_km,
        "land": rings,
    }
    text = json.dumps(result, ensure_ascii=False, separators=(",", ":"))
    args.output.write_text(text + "\n", encoding="utf-8")
    points = sum(len(ring) for polygon in rings for ring in polygon)
    print(f"{args.output}: {len(rings)} areas, {points} points, {len(text) / 1000:.0f} kB")
    if not rings:
        print("Warning: there is no land in this area.")


if __name__ == "__main__":
    main()
