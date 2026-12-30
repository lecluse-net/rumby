"""Build the live joint tracks from the silent club tutorial w5JRrTOXDJY.

Run with a local 720p source, MediaPipe full pose model, and a working
directory. Requires ffmpeg, Python, numpy and mediapipe. No network I/O.
"""
import argparse
from pathlib import Path
import subprocess
import numpy as np

FPS = 12


def detect(movie, model, directory, start):
    import sys
    sys.modules["sounddevice"] = None  # The extractor never opens an audio device.
    import mediapipe as mp
    from mediapipe.tasks.python import vision
    options = vision.PoseLandmarkerOptions(
        base_options=mp.tasks.BaseOptions(model_asset_path=str(model)),
        running_mode=vision.RunningMode.VIDEO,
        min_pose_detection_confidence=.45, min_tracking_confidence=.5)
    cmd = ["ffmpeg", "-loglevel", "error", "-threads", "2", "-ss", str(start),
           "-i", str(movie), "-t", "120", "-vf", f"fps={FPS},crop=720:720,scale=480:480",
           "-pix_fmt", "rgb24", "-threads", "1", "-f", "rawvideo", "-"]
    samples = []
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc, \
            vision.PoseLandmarker.create_from_options(options) as detector:
        while frame := proc.stdout.read(480*480*3):
            img = mp.Image(image_format=mp.ImageFormat.SRGB,
                           data=np.frombuffer(frame, np.uint8).reshape(480, 480, 3))
            result = detector.detect_for_video(img, int(len(samples)*1000/FPS))
            samples.append([[p.x, p.y, p.z, p.visibility] for p in result.pose_landmarks[0]]
                           if result.pose_landmarks else np.full((33, 4), np.nan))
        if proc.wait():
            raise RuntimeError("video decoding failed")
    np.save(directory/f"joints-{start}.npy", np.array(samples, dtype=np.float32))

# Frontal takes with visible hands and feet. Estimate the count duration
# separately in each section from the vertical motion of the pelvis.
TAKES = [(51,90),(146,111),(190,111),(207,111),(218,111),(260,111),
         (339,90),(350,90),(402,90),(446,127),(459,127),(469,127),
         (491,127),(537,127),(549,127),(558,127),(624,89),(700,89),
         (711,89),(790,120),(800,120),(811,120),(844,120),(877,120),
         (888,120),(855,120),(662,89),(601,89),(679,89),(866,120)]


def blur(a):
    padded = np.pad(a, [(2, 2)] + [(0, 0)]*(a.ndim-1), mode="edge")
    return sum(k*padded[i:i+len(a)] for i,k in enumerate([1,4,6,4,1])) / 16


def length(v):
    return np.linalg.norm(v, axis=1)


def clipped(v, maximum):
    return v * np.minimum(1., maximum / np.maximum(length(v), .01))[:, None]


def take(samples, start, bpm):
    count = FPS*60/bpm
    raw = samples[start*FPS:start*FPS+int(17*count)+2].copy()
    pelvis = raw[:, 23:25, 1].mean(1)
    # Centre the first count on absorption, averaging over all sixteen hits.
    offsets = np.arange(16)*count
    phase = max(range(round(count)), key=lambda j: pelvis[(offsets+j).round().astype(int)].mean())
    times = phase + np.arange(96)*count/6
    frame = times.astype(int)
    points = blur(raw[:, :, :3])
    p = points[frame] + (points[frame+1]-points[frame])*(times-frame)[:,None,None]
    hip = p[:,23:25].mean(1)
    rib = p[:,11:13].mean(1)
    ankle = p[:,27:29]
    scale = 72/np.median(ankle[:,:,1].max(1)-rib[:,1])
    center = (np.percentile(hip[:,0], 95)+np.percentile(hip[:,0], 5))/2
    floor = ankle[:,:,1].max(1)
    drop = np.clip(45-(floor-hip[:,1])*scale, -1, 10)
    sway = (hip[:,0]-center)*scale
    lean = (rib[:,0]-hip[:,0])*scale
    yaw = (p[:,12,2]-p[:,11,2])*scale/26
    slope = (p[:,11,1]-p[:,12,1])*scale
    head = (p[:,0,0]-rib[:,0])*scale
    neck = (rib[:,1]-p[:,0,1])*scale
    gaze = (p[:,0,0]-p[:,7:9,0].mean(1))*scale
    channels = [sway, drop, lean, yaw*12, slope, head, neck, gaze]
    for j, sign in [(1,-1),(0,1)]:
        upper = clipped((p[:,13+j,:2]-p[:,11+j,:2])*scale,16.2)
        lower = clipped((p[:,15+j,:2]-p[:,13+j,:2])*scale,14.4)
        hand = (p[:,19+j,:2]-p[:,15+j,:2])*scale
        foot_x = (ankle[:,j,0]-center)*scale
        lift = np.maximum(0,(floor-ankle[:,j,1])*scale-.65)
        # When both soles are close to the floor, lateral velocity can
        # identify the returning shoe even with very little vertical travel.
        speed = np.abs(np.gradient(foot_x))
        other = np.abs(np.gradient(ankle[:,1-j,0]))*scale
        lift = np.maximum(lift,np.clip((speed-other-.28)*1.3,0,2.4))
        knee = (p[:,25+j,0]-(p[:,23+j,0]+ankle[:,j,0])/2)*scale
        channels.extend([*upper.T,*lower.T,*hand.T,foot_x,lift,knee])
    result = np.stack(channels,axis=1)
    # Resolve conflicting height and velocity estimates before locking
    # the stance. Leave room for double support in the cubic interpolator.
    heights = result[:, [15, 24]]
    free = np.where(heights.max(1) < .35, -1, heights.argmax(1))
    free[:8] = free[-8:] = -1
    for i in range(3, len(free)):
        if free[i] >= 0 and 1-free[i] in free[i-3:i]:
            free[i] = -1
    for side, column in enumerate([14, 23]):
        grounded = free != side
        result[grounded, column+1] = 0
        # Fit a smooth path with a common position for each support.
        # A very brief lift cannot carry a foot across the entire stance.
        labels = np.cumsum(~(grounded & np.roll(grounded, 1)))
        mapping = np.eye(labels.max()+1)[labels]
        curve = np.diff(mapping, n=2, axis=0)
        coords = np.linalg.solve(mapping.T @ mapping + 6*curve.T @ curve,
                                  mapping.T @ result[:,column])
        result[:,column] = mapping @ coords
        result[:,column+1] = blur(result[:,column+1]) * ~grounded
    assert np.isfinite(result).all(), start
    return np.rint(np.clip(result*4,-127,127)).astype('i1')


def write(directory):
    samples = np.concatenate([np.load(directory/f"joints-{s}.npy") for s in range(0,938,120)])
    data = np.stack([take(samples, *spec) for spec in TAKES])
    assert data.shape == (30,96,26)
    root = Path(__file__).resolve().parents[1]
    data.tofile(root/"src/desktop/karaoke/visuals/dancers/motion.bin")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("movie", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    args.directory.mkdir(exist_ok=True, parents=True)
    for start in range(0,938,120):
        detect(args.movie,args.model,args.directory,start)
    write(args.directory)
