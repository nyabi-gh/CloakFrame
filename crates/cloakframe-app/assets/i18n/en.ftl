# The source text. ko.ftl and ja.ftl translate these ids; an id missing there falls back to this.

app-name = CloakFrame

drop-hint = Drag files or folders into this window
drop-release = Release to add { $count ->
    [one] one item
   *[other] { $count } items
}
add-files = Add Files…
add-folder = Add Folder…
clear-list = Remove All
scanning = Looking for photos and videos…
unreadable = Cannot read { $path }

what = What to hide
faces = Faces
plates = License plates
how = Mask style
method-fill = Fill
method-mosaic = Mosaic
method-blur = Blur
method-image = Image
custom-image = Image
choose-image = Choose…
change-image = Change…
image-filter = Images
image-unreadable = Could not read the chosen image: { $error }
strength = Strength
shape = Shape
shape-rectangle = Rectangle
shape-ellipse = Ellipse
coverage = Coverage
coverage-narrow = Narrow
coverage-standard = Standard
coverage-wide = Wide
coverage-hint = How far past the detected face or plate to mask, on every side: narrow 8%, standard 18%, wide 30% of its size.
models-need-one = Choose faces, license plates, or both.

output-folder = Output folder
choose-folder = Choose…
start = Start
start-needs-files = Add photos or videos first.
start-needs-image = Choose an image to mask with first.
start-image-unreadable = Choose a readable image to mask with.
start-scanning = Wait until the photos and videos are found.
start-needs-output = Choose an output folder first.

menu-app-about = About CloakFrame
menu-app-quit = Quit CloakFrame
menu-file = File
menu-file-quit = Exit
menu-edit = Edit
menu-edit-undo = Undo
menu-edit-redo = Redo
menu-edit-cut = Cut
menu-edit-copy = Copy
menu-edit-paste = Paste
menu-edit-select-all = Select All
menu-view = View
menu-help = Help

theme = Theme
theme-system = System
theme-light = Light
theme-dark = Dark
language = Language
language-system = System

about-title = About CloakFrame
about-version = Version { $version }
about-license = CloakFrame is free software under the Apache License 2.0.
about-graphics = Graphics: { $graphics }
about-third-party = Third-party notices
about-models = Detection models
close = Close

settings-unknown-keys = Settings this version does not know were kept: { $keys }
settings-unreadable = The settings file could not be read and was left as it is: { $error }
settings-newer = A newer version of CloakFrame wrote the settings (format { $version }); changes here are not saved.

review-first = Review before saving
running = Processing
cancel = Cancel
state-queued = Waiting
state-analyzing = Analyzing
state-analyzed = Analyzed
state-needs-review = Needs review
state-rendering = Saving
state-verified = Checked
state-published = Saved
state-failed = Failed
state-cancelled = Cancelled
state-cancelling = Cancelling
summary-saved = { $count } saved
summary-review = { $count } to review
summary-failed = { $count } failed
summary-cancelled = { $count } cancelled
summary-none = Nothing was saved
summary-with-details = { $counts } — { $details }
summary-missed-faces = faces missed for { $seconds } s in { $videos ->
    [one] one video
   *[other] { $videos } videos
}
summary-missed-plates = license plates missed for { $seconds } s in { $videos ->
    [one] one video
   *[other] { $videos } videos
}
summary-capped = the detection limit reached in { $count ->
    [one] one item
   *[other] { $count } items
}
summary-weak = { $count ->
    [one] an uncertain detection in one item
   *[other] uncertain detections in { $count } items
}
summary-failed-frames = frames that could not be analyzed in { $count ->
    [one] one video
   *[other] { $count } videos
}
list-separator = {", "}
problem-missed-face = Face lost in frames { $first }–{ $last } ({ $seconds } s)
problem-missed-plate = License plate lost in frames { $first }–{ $last } ({ $seconds } s)
problem-capped = Detection limit reached: { $kept } of { $found } kept
problem-failed-frame = Frame { $frame } could not be analyzed
problem-weak = Uncertain detection (score { $score })
progress-percent = { $percent }%
progress-left-estimating = estimating the time left
progress-left-under-minute = less than a minute left
progress-left-minutes = about { $minutes ->
    [one] one minute
   *[other] { $minutes } minutes
} left
progress-left-hours = about { $hours } h { $minutes } min left
run-session-kept = You can return to pending files in Reviews, even after restarting the app.
item-reveal = Show in Folder
item-open = Open
masked-nothing = Nothing masked
masked-faces = { $faces ->
    [one] 1 face
   *[other] { $faces } faces
}
masked-plates = { $plates ->
    [one] 1 license plate
   *[other] { $plates } license plates
}
masked-both = { $faces ->
    [one] 1 face
   *[other] { $faces } faces
} · { $plates ->
    [one] 1 license plate
   *[other] { $plates } license plates
}
item-reveal-source = Show Original
shell-failed = Cannot show { $path }: { $error }
log-title = Details
log-copy = Copy
quit-title = A run is in progress
quit-body = Quitting cancels it. Saved files stay, and the items waiting for review are kept for later.
quit-confirm = Cancel and Quit
quit-keep = Keep Working
quit-waiting = Stopping; the window closes once the run has stopped.

sessions-title = Waiting for review
session-age = { $days ->
    [0] Today { $time }
    [1] Yesterday { $time }
   *[other] { $days } days ago
}
session-row = { $items ->
    [one] one item
   *[other] { $items } items
} for { $output }
session-changed = { $count ->
    [one] one original changed
   *[other] { $count } originals changed
}
session-unreadable = Cannot read it: { $error }
session-discard = Discard…
session-item-changed = The original changed or is gone; run it again
discard-title = Discard this review?
discard-body = The detections kept for the review are deleted. The originals and the saved files stay as they are.
discard-confirm = Discard
discard-keep = Keep
start-needs-runtime = ONNX Runtime was not found next to the app.
model-missing = The detection model { $name } is not downloaded yet.
videos-left-out = { $count ->
    [one] One video is left out: this installation has no FFmpeg, which videos need.
   *[other] { $count } videos are left out: this installation has no FFmpeg, which videos need.
}

models-title = Detection models
models-open = Detection Models…
models-folder = Folder: { $path }
model-name-yolo5face-n = YOLO5Face-n (faces, recommended)
model-name-yunet = YuNet (faces, fast)
model-name-plates = YOLOv9-t (license plates)
model-terms-yolo5face-n = Converted from YOLO5Face (GPL-3.0) and trained on WIDER FACE, a dataset for non-commercial research: use it for non-commercial purposes only.
model-terms-yunet = From the OpenCV Zoo under the MIT license.
model-terms-plates = From the open-image-models project under the MIT license; the terms of YOLOv9, which it builds on, also apply.
model-size = { $size } MB
model-license = License: { $license }
model-present = Downloaded
model-not-downloaded = Not downloaded
model-different = The file in its place is not this model; downloading replaces it.
model-accept-terms = I accept these terms
model-download = Download
model-download-failed = The download failed: { $error }

item-review = Review
start-during-review = Close the review first.
review-in-use = Another run or review has this session open.
review-done = Every item of this review is saved.
review-options-guessed = The app did not make this session, so it is saved with the current settings; items analyzed with other settings are refused.
review-badge-changed = Original changed
review-badge-saving = Saving…
review-badge-again = Decide again
review-badge-conflict = Output name conflict
review-badge-problems = { $count ->
    [one] One problem
   *[other] { $count } problems
}
review-badge-nothing = Nothing detected
review-badge-waiting = To review
editor-canvas = Photo editor
editor-previous = Previous
editor-next = Next
editor-position = { $at } of { $count }
editor-failed = Not saved: { $error }
editor-detections = { $count ->
    [one] { $masked } of one detection masked
   *[other] { $masked } of { $count } detections masked
}
editor-problems = To resolve
editor-problem-open = Not resolved
editor-problem-covered = Covered by a mask
editor-problem-dismissed = Nothing to mask
editor-cover = Mask It
editor-dismiss = Nothing to Mask
editor-reopen = Reopen
editor-undo = Undo
editor-redo = Redo
editor-shortcuts = ? Shortcuts
editor-approve = Approve and Save
editor-approve-blocked = Resolve every problem first, or save with warnings from the More menu.
editor-export-warnings = Save with Warnings…
editor-more = More
editor-export-plain = Export Without Anonymization…
review-left = { $count ->
    [0] Nothing left to review
    [one] 1 left to review
   *[other] { $count } left to review
}
review-discard = Discard This Review…
review-kept = Saved items
editor-fit = Fit
editor-solve-first = Resolve the problems to save
editor-added-title = Areas you added
editor-added-area = Area { $n }
editor-remove = Remove
editor-hint = Click to mask or unmask · Drag to add an area · Hold Space to see the result
editor-kind-face = Face
editor-kind-plate = License plate
editor-kind-drawn = Drawn
editor-track-weak = Not sure
editor-video-total = / { $total } · frame { $frame }
editor-video-loading = Opening the video…
editor-video-unreadable = The video cannot be shown: { $error }
editor-video-canvas = Video editor
editor-video-decoding = Decoding the frame…
editor-video-frame-failed = The frame cannot be shown: { $error }
editor-video-play = Play
editor-video-stop = Stop
editor-video-masked = Mask during playback
editor-timeline = Timeline
editor-tracks = { $count ->
    [one] One track, { $masked } masked
   *[other] { $count } tracks, { $masked } masked
}
editor-track-low = Low confidence: masked, but check it is a face or plate.
editor-drawn-start = Start Here
editor-drawn-end = End Here
editor-drawn-remove-keyframe = Remove This Keyframe
editor-drawn-remove = Remove Track
editor-cover-gap = Draw a Track Over It
editor-loading = Opening the photo…
editor-unreadable = The photo cannot be shown: { $error }
editor-preview = Masking preview
refused-settings = This item was analyzed with other settings; run it again.
refused-stale = This item was decided elsewhere meanwhile; open the review again.
refused-name = The output folder already has a file of this name. A free name: { $name }
refused-rename = Save as { $name }
refused-invalid-name = The output name is not a valid file name.
refused-unresolved = This item still has unresolved problems.
refused-not-covered = An added area no longer covers a problem marked as covered by it.
refused-internal = The decision was refused because of a fault in CloakFrame: { $reason }
confirm-warnings-title = Save with unresolved problems?
confirm-warnings-body = { $count ->
    [one] One problem is
   *[other] { $count } problems are
} not resolved, so a face or license plate may be left unmasked. The item is not counted as finished normally.
confirm-warnings = Save with Warnings
confirm-plain-title = Export without anonymization?
confirm-plain-body = Nothing is masked: the item is saved again under the metadata rules only. The item is not counted as finished normally.
confirm-plain = Export Without Anonymization
confirm-cancel = Cancel
shortcuts-title = Shortcuts
shortcuts-close = Close
keys-click = Click
keys-drag = Drag
keys-arrows = Arrow keys
keys-alt-arrows = Alt + arrow keys
keys-space = Space (hold)
keys-m = M (hold)
keys-alt-command-arrows = Alt + { $command } + arrow keys
video-shortcut-click = Mask or unmask a track; select a drawn track
video-shortcut-drag = Draw a track from this frame for a second; drag a drawn box to set it at this frame
video-shortcut-space = Play or stop
video-shortcut-mask = Show this frame masked
video-shortcut-frames = Previous or next frame (Shift: one second)
video-shortcut-ends = First or last frame
video-shortcut-gaps = Previous or next gap
video-shortcut-enter = Mask or unmask the selected track
video-shortcut-alt-arrows = Move the selected drawn box at this frame (Shift: 10 pixels)
video-shortcut-resize = Resize the selected drawn box at this frame
video-shortcut-delete = Remove the selected drawn track
shortcut-click = Mask or unmask a detection; select an added area
shortcut-drag = Add an area to mask; drag an added area to move it
shortcut-tab = Select the next or previous box
shortcut-enter = Mask or unmask the selected detection
shortcut-arrows = Move the selected area (Shift: 10 pixels); move the view
shortcut-alt-arrows = Resize the selected area
shortcut-delete = Remove the selected area
shortcut-space = Preview the masking
shortcut-undo = Undo
shortcut-redo = Redo
shortcut-zoom = Zoom in, zoom out, fit, full resolution
shortcut-pages = Previous or next item
shortcut-help = Show or hide this list
shortcut-scroll = Scroll to move the view; pinch or Ctrl + scroll to zoom.

editor-cancelled = Not saved: cancelled

run-failed = The run could not start: { $error }
run-failed-no-data-folder = There is no app data folder for this user.

failure-unsupported = This file's format or content is not one CloakFrame processes.
failure-too-large = This file is larger than CloakFrame processes at once.
failure-unreadable = The file cannot be read; it may be damaged.
failure-unreadable-audio = This video's sound is in a format CloakFrame cannot read. To process it without sound, turn on Remove audio from videos in Settings.
failure-source-changed = The file changed or went away while it was processed; run it again.
failure-name-taken = A file of the output's name appeared during the run, and was not replaced.
failure-output = The output cannot be written to the output folder.
failure-encode = The output could not be encoded.
failure-detection = Detection failed on this file.
failure-tool = FFmpeg could not be started.
failure-other = Something went wrong with this file.

note-color-converted = Colors converted to sRGB
note-color-profile-ignored = An unusable color profile was dropped; the colors were read as sRGB
note-nothing-detected = Nothing was detected
note-tracked-nothing = Nothing was tracked
note-tracked-faces = Tracked { $faces ->
    [one] one face
   *[other] { $faces } faces
}
note-tracked-plates = Tracked { $plates ->
    [one] one license plate
   *[other] { $plates } license plates
}
note-tracked-both = Tracked { $faces ->
    [one] one face
   *[other] { $faces } faces
} and { $plates ->
    [one] one license plate
   *[other] { $plates } license plates
}
note-analyzed-again-on-cpu = The GPU failed, so this item was analyzed again on the CPU, as is the rest of the run
note-encoded-again-in-software = The hardware encoder { $encoder } failed, so this video was encoded again in software, as is the rest of the run: { $reason }
note-padded = The odd size was padded to { $width }×{ $height }
note-folder-not-flushed = Saved, but the output folder could not be flushed to disk
note-temp-file-left = Saved, but a temporary file was left next to it; a later run removes it
note-records-left = Saved, but the video's analysis records were left in the app's data folder; a later run removes them

run-note-not-swept = Cannot remove { $path }: { $error }
run-note-model-copied = Copied { $name } from CloakFrame 1.12.1 ({ $from })
run-note-legacy-coreml = Cannot remove the models CloakFrame 1.12.1 compiled for CoreML: { $error }
run-note-unused-coreml = Cannot remove compiled CoreML models this version does not use: { $error }
run-note-gpu-pack-unused = The NVIDIA GPU pack is not used: { $error }
run-note-no-estimate = Cannot estimate the work: { $error }
run-note-session-not-saved = Cannot save the review session: { $error }
run-note-records-left = Cannot remove the video analysis records in { $path }: { $error }
run-note-left-out-not-analyzed = { $name } cannot wait for review: the run kept no record of what it analyzed.
run-note-left-out-changed = { $name } cannot wait for review: it changed or went away after it was analyzed.

face-model = Face model
face-model-accurate = Accurate · YOLO5Face-n
face-model-fast = Fast · YuNet
sensitivity = Sensitivity
sensitivity-lowest = Lowest
sensitivity-low = Low
sensitivity-default = Default
sensitivity-high = High
sensitivity-highest = Highest
sensitivity-hint = Higher sensitivity catches more faces and plates but can mask other areas too. Detection threshold is { $score }.
tiles = Look for small faces in tiles
tiles-hint = Scans large photos and videos in smaller sections to find more small faces. This takes longer.
keep-metadata = Preserve selected EXIF metadata
keep-metadata-hint = Photos keep no metadata by default. Enable this to copy the camera, lens, exposure and capture time. Location is optional. Videos always omit metadata.
keep-gps = Also keep location (GPS)
remove-audio = Remove audio from videos
remove-audio-hint = Videos keep audio by default. Voices, names and other spoken details remain audible.
video-quality = Video quality
video-quality-high = High (near-original)
video-quality-balanced = Balanced
video-quality-space-saver = Smaller files
video-quality-hint = Quality of re-encoded videos. Higher quality produces larger files.
video-codec = Video codec
video-codec-h264 = H.264 (most compatible)
video-codec-hevc = HEVC (smaller files)
video-codec-hint = Codec for re-encoded videos. HEVC produces smaller files but may not play on older devices.
gpu = Use GPU acceleration
gpu-hint = Uses the GPU for detection and video encoding when available.
sample-alt = Anonymization style preview

found-list = Photos and videos to process
found-photo = Photo { $name }
found-video = Video { $name }
run-list = Items of this run
review-queue = Items to review

graphics-failed-title = CloakFrame cannot start
graphics-failed =
    CloakFrame could not draw its window with the graphics this computer offers. Updating the graphics driver may help.

    { $errors }

new-task = New Task
add = Add…
add-menu-files = Files…
add-menu-folder = Folder…
choose-files = Choose Files…
found-photos = { $photos ->
    [one] one photo
   *[other] { $photos } photos
}
found-videos = { $videos ->
    [one] one video
   *[other] { $videos } videos
}
found-counts = { found-photos } · { found-videos }
skipped-summary = { $count ->
    [one] One file is
   *[other] { $count } files are
} not processed — { $parts }
skipped-part-type = { $count } { $extension } (unsupported type)
skipped-part-no-extension = { $count } without an extension
skipped-part-unreadable = { $count } unreadable
change-folder = Change…
done = Done
session-unreadable-short = Cannot be read
result-title = Processing complete
cancel-all = Cancel All
cancel-item = Cancel This Item
review-all = Start Review
run-ended = { $when } · { $folder }

menu-check-updates = Check for Updates…
menu-check-updates-on-start = Check for Updates on Startup
update-checking = Checking for updates…
update-none = You have the newest version, CloakFrame { $version }.
update-check-failed = Could not check for updates: { $error }
update-available = CloakFrame { $version } is available.
update-install = Update
update-later = Later
update-downloading = Downloading CloakFrame { $version }…
update-ready = CloakFrame { $version } has been downloaded. Restart now to finish installing?
update-restart = Restart Now
update-restart-after-run = Available once the work in progress has finished.
update-failed = The update could not be installed: { $error }
update-refused = The update was refused because it could not be verified. Nothing was installed.

gpu-pack-title = NVIDIA GPU
gpu-pack-name = NVIDIA GPU pack (CUDA)
gpu-pack-size = { $download } MB download, { $installed } MB installed
gpu-pack-about = Runs detection on an NVIDIA GPU. It needs the NVIDIA driver and is downloaded from GitHub and PyPI.
gpu-pack-terms = NVIDIA's terms apply to these files:
gpu-pack-remove = Remove
gpu-pack-damaged = The GPU pack is incomplete and is not used: { $reason }. Download it again to repair it.
gpu-pack-restart = Restart CloakFrame to use the GPU pack.

settings-title = Settings
settings-open = Settings…
settings-next-run = Settings other than language and theme apply from the next run.
settings-tab-general = General
settings-tab-detection = Detection
settings-tab-output = Output
settings-photos = Photos
settings-videos = Videos
choose-input-folder = Choose Folder…
found-remove = Remove { $name }
models-needed = Download the detection models this task needs.
start-needs-models = Download the detection models first.
output-group = Save
result-title-review = Detection results
editor-back = List
drop-formats = JPG, PNG, WebP, TIFF, BMP · MP4, MOV, M4V, WebM
strength-hint = Higher makes the mosaic blocks larger and hides more detail.
face-model-disabled = Faces is currently off on the main screen; this model applies when Faces is enabled.
model-download-accept = Accept the terms before downloading.
leave-review-title = Leave this review?
leave-review-body-rendering = Some items are still saving. Leaving cancels them, and unapproved edits are lost.
leave-review-body-edits = You have unapproved edits in this review. Leaving discards them; saved items stay.
leave-review-confirm = Leave
leave-review-stay = Stay
editor-drawn-item = Drawn { $n }
editor-video-hold-mask = Hold M to preview masked
shortcut-approve = Approve and save
shortcut-pane = Switch between canvas and panel
current-task = Current task
review-library = Reviews
show-reviews = Show pending reviews
hide-reviews = Hide pending reviews
reviews-empty = Tasks you choose to review before saving will appear here.
local-only = On-device processing
local-hint = Your files stay on this device. CloakFrame saves separate copies and leaves the originals untouched.
drop-title = Add photos and videos
input-title = Files
grid-view = Grid view
list-view = List view
input-preview = Preview original
sample-toggle = Show example
sample-before = Original
sample-after = Mask preview
sample-hint = Example of the masking style. Detection runs when you start.
audio-kept = Video audio will be kept
audio-removed = Video audio will be removed
audio-removed-hint = Saved videos will have no audio track. The originals stay unchanged.
gps-kept = Photo location will be kept
metadata-kept = Camera metadata will be kept
review-off-hint = Files without warnings will be saved automatically.
review-on-hint = Check detected areas before saving copies.
state-plain = Saved without masking
state-warnings = Saved with warnings
state-reviewed = Reviewed
result-not-kept = There is no saved review for the remaining items. Start a new task to process them again.
result-unprotected = Some files were saved without masking or with unresolved warnings. Check them before sharing.
result-all = All files
result-pending = To review
result-saved = Saved
result-failed = Failed
result-cancelled = Cancelled
review-continue = Continue review
review-in-progress = Saving the reviewed files…
review-counts = { $saved } of { $total } saved
review-info = Review items with warnings first, then check anything the detector may have missed.
result-title-attention = Check the results
result-title-stopped = Processing stopped
review-saving = Saving and saved items
editor-zoom-out = Zoom out
editor-zoom-in = Zoom in
editor-actual = Actual size
editor-preview-toggle = Preview
editor-preview-help = Toggle the masked preview. Press Esc to return to editing.
editor-no-masks = No areas are masked. Drag on the image to add one.
editor-confidence = Confidence
editor-range = Time range
editor-frame-previous = Previous frame
editor-frame-next = Next frame
settings-appearance = Appearance
settings-performance = Processing
settings-detector = Face detection
settings-accuracy = Detection sensitivity
settings-startup = Startup
settings-encoding = Video quality and format
summary-warnings = { $count } saved with warnings
summary-plain = { $count } saved without masking
result-flagged = Check before sharing
file-photo = Photo
file-video = Video
retained-audio = Saved videos keep any audio, including voices.
retained-gps = Saved photos may include camera data and GPS coordinates.
retained-metadata = Saved photos may include camera data and capture time.
result-compare = Compare with original
result-first-frame = First video frame
result-photo = Photo preview
result-copy = Saved copy
result-original = Original
result-no-preview = Preview unavailable
privacy-metadata-stripped = Photo metadata will be removed
privacy-open-output = Output settings…
inputs-removed-undo = { $count ->
    [one] Removed one file from the list.
   *[other] Removed { $count } files from the list.
}
models-open-folder = Open Folder
model-switch-mit = Use MIT model (YuNet)
result-compare-split = Split
result-compare-side = Side by side
result-compare-divider = Original width (%)
result-compare-drag-hint = Original on the left, saved copy on the right. Drag the divider or use the left and right arrow keys.
run-open-output = Open Output Folder
item-compare = Compare
editor-tool-pan = Pan view (H)
editor-live-mask = Show mask while editing
editor-mask-all = Mask all
editor-unmask-all = Unmask all
review-approve-ready = Approve Ready
review-approve-ready-title = Approve all items without warnings?
review-approve-ready-body = { $count ->
    [one] Save one item that has no unresolved problems.
   *[other] Save { $count } items that have no unresolved problems.
}
review-approve-ready-confirm = Approve and Save All
review-filter-problems = With problems
review-filter-ready = Ready
timeline-zoom-in = Zoom in timeline
timeline-zoom-out = Zoom out timeline
timeline-zoom-reset = Reset timeline zoom
fill-color = Color
fill-color-black = Black
fill-color-charcoal = Charcoal
fill-color-gray = Gray
fill-color-white = White
blur-strength-hint = Higher blurs more strongly and hides more detail.
editor-mask-style = Mask style
