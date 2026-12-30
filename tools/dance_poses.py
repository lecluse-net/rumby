"""Retarget silent reference clips to Rumby's front-facing silhouettes.

Run with Python, mediapipe, numpy and ffmpeg. Arguments are a local MediaPipe
Pose Landmarker model and three local video paths in the order listed below.
Only joint measurements are included in the Rust build.
"""
import argparse
from pathlib import Path
import subprocess
import numpy as np

# Source id, start and end in seconds. One phrase occupies 32 musical counts.
PHRASES = [
    ("Club", 0, 457, 473),
    ("Shuffle", 1, 4.5, 20.5),
    ("Stage", 2, 0, 14.5),
    ("Cross", 0, 390, 406),
]
SOURCES = ["w5JRrTOXDJY", "zbd8lPOSW24", "ZpZmFQMzkCI"]
FRAMES = 128


def detect(model_path, path, source):
    import mediapipe as mp
    from mediapipe.tasks.python import vision
    w, h = (360, 640) if source else (480, 480)
    filters = ["fps=6,crop=720:720,scale=480:480", "fps=12",
               "fps=12,crop=220:640,pad=360:640:70:0"]
    options = vision.PoseLandmarkerOptions(
        base_options=mp.tasks.BaseOptions(model_asset_path=model_path),
        running_mode=vision.RunningMode.VIDEO,
        min_pose_detection_confidence=.4, min_tracking_confidence=.45)
    data = []
    cmd = ["ffmpeg", "-loglevel", "error", "-i", path, "-vf", filters[source],
           "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc, \
            vision.PoseLandmarker.create_from_options(options) as model:
        while frame := proc.stdout.read(w*h*3):
            img = mp.Image(image_format=mp.ImageFormat.SRGB,
                           data=np.frombuffer(frame, np.uint8).reshape(h, w, 3))
            result = model.detect_for_video(img, int(len(data)*1000/(12 if source else 6)))
            data.append([[p.x*w, p.y*h, p.z*w, p.visibility] for p in result.pose_landmarks[0]]
                        if result.pose_landmarks else np.full((33, 4), np.nan))
        if proc.wait():
            raise RuntimeError("ffmpeg failed")
    return np.array(data)


def smooth(x):
    return np.convolve(np.pad(x, 1, mode="edge"), [.21, .58, .21], "valid")


def track(data, source, start, end):
    rate = 12 if source else 6
    points = data[int(start*rate):int(end*rate)].copy()
    # Ignore lost detections and interpolate only between reliable joints.
    for joint in points.transpose(1, 0, 2):
        good = np.flatnonzero(joint[:, 3] > .25)
        if not len(good):
            continue
        for axis in joint.T[:3]:
            axis[:] = np.interp(np.arange(len(axis)), good, axis[good])
    shoulders = points[:, 11:13].mean(1)
    hips = points[:, 23:25].mean(1)
    ankles = points[:, 27:29]
    scale = 29 / np.median(hips[:, 1] - shoulders[:, 1])
    span = (ankles[:, :, 1].max(1) - hips[:, 1])
    # Keep weight over the supporting shoe, remove camera travel.
    support = np.clip((ankles[:, 0, 1] - ankles[:, 1, 1])*scale / 8, -1, 1)
    shift = (hips[:, 0] - ankles[:, :, 0].mean(1))*scale
    lean = np.clip((shoulders[:, 0]-hips[:, 0])*scale, -7, 7)
    turn = np.clip((points[:, 12, 2]-points[:, 11, 2])*scale/22, -.8, .8)
    tilt = np.clip((points[:, 11, 1]-points[:, 12, 1])*scale, -3.4, 3.4)
    head = np.clip((points[:, 0, 0]-shoulders[:, 0])*scale, -5, 5)
    channels = [np.clip(shift*.65+support*4, -10, 10),
                np.clip(2+(np.percentile(span, 80)-span)*scale, 0, 9), lean, turn, tilt, head]
    for j, sign in [(1, -1), (0, 1)]:
        arm = points[:, 13+j] - points[:, 11+j]
        fore = points[:, 15+j] - points[:, 13+j]
        angle = lambda v: np.arctan2(sign*v[:, 0], v[:, 1]) - sign*lean/29
        upper = np.clip(angle(arm), .12, 3.)
        # A wrist passing above the elbow crosses the atan2 branch cut.
        # Keep the direction of flexion until it visibly unfolds.
        flex = (angle(fore)-upper+np.pi) % (2*np.pi)-np.pi
        for i in range(1, len(flex)):
            if abs(flex[i]-flex[i-1]) > np.pi and abs(flex[i]) > 1.65:
                flex[i] = np.copysign(abs(flex[i]), flex[i-1])
        lower = upper + np.clip(flex, -2.2, 2.1)
        reach = np.clip(np.linalg.norm(fore[:, :2], axis=1)*scale/14.4, .67, 1.)
        foot = ankles[:, j]
        # Signed separation from the planted shoe preserves crosses even
        # when the camera follows the dancer across the floor.
        lift = np.clip((ankles[:, 1-j, 1]-foot[:, 1])*scale-.45, 0, 19)
        inward = np.clip((foot[:, 0]-ankles[:, 1-j, 0])*scale*sign, -5, 33)
        knee = points[:, 25+j, 0] - (points[:, 23+j, 0]+foot[:, 0])*.5
        channels.extend([upper, lower, reach, inward, lift, np.clip(knee*scale*sign, -8, 10)])
    # Keep source timing, including holds. Bound changes between neighbouring
    # keys in both directions so an occlusion cannot whip a wrist around.
    limits = [4, 3, 2, .28, 1.6, 1.6] + [.36, .51, .14, 10, 10, 4]*2
    frames = []
    for channel, limit in zip(channels, limits):
        values = np.interp(np.arange(FRAMES)*len(channel)/FRAMES,
                           np.arange(len(channel)), smooth(channel))
        for seq in (values, values[::-1]):
            for i in range(1, len(seq)):
                seq[i] = seq[i-1]+np.clip(seq[i]-seq[i-1], -limit, limit)
        frames.append(smooth(values))
    # Keep a separate 2D reference for the review page. It never drives
    # the runtime skeleton. Remove camera translation but keep body sway.
    joints = points[:, [0,11,12,13,14,15,16,23,24,25,26,27,28], :2].copy()
    center = (hips[:, 0] + ankles[:, :, 0].mean(1))*.5
    joints[:, :, 0] -= center[:, None]
    joints[:, :, 1] -= ankles[:, :, 1].max(1)[:, None]
    raw = joints.reshape(len(points), -1)*scale
    reference = np.array([np.interp(np.arange(FRAMES)*len(row)/FRAMES,
                          np.arange(len(row)), row) for row in raw.T]).T
    return np.array(frames).T, reference


def emit(data):
    out = ["// Generated by tools/dance_poses.py. Hundredths of pose units or radians."]
    references = {}
    for name, source, start, end in PHRASES:
        poses, ref = track(data[source], source, start, end)
        assert np.isfinite(poses).all() and np.isfinite(ref).all()
        references["Track"+name] = np.rint(ref*10).astype(int).tolist()
        out += [f"// {SOURCES[source]}  {start}–{end} s", "#[rustfmt::skip]",
                f"pub(super) static {name.upper()}: [[i16; 18]; {FRAMES}] = ["]
        for row in np.rint(poses*100).astype(int):
            out.append("    ["+", ".join(map(str, row))+"],")
        out.append("];")
    root = Path(__file__).resolve().parents[1]
    import json
    (root/"src/desktop/karaoke/visuals/dancers/references.json").write_text(
        json.dumps(references, separators=(",", ":"))+"\n")
    (root/"src/desktop/karaoke/visuals/dancers/tracks.rs").write_text("\n".join(out)+"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model")
    parser.add_argument("clips", nargs=3)
    args = parser.parse_args()
    emit([detect(args.model, path, i) for i, path in enumerate(args.clips)])
