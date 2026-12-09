/* The audio device, MIDI input and standard input (SPEC.md sections 9.1,
 * 9.8 and 9.9). Linked only into programs that use them, with the
 * AudioToolbox, CoreAudio, CoreMIDI and CoreFoundation frameworks.
 *
 * Every fallible function returns 0 on success, or the error variant's
 * ordinal plus 1, and writes its result only on success (motl_rt.h). */
#ifndef MOTL_AUDIO_H
#define MOTL_AUDIO_H

#include <stdbool.h>
#include <stdint.h>

/* Handles. Move-only in MotL. */
typedef struct { struct motl_audio_device *device; } motl_audio;
typedef struct { struct motl_midi_port *port; } motl_midi;

/* A MIDI 1.0 channel message: status byte (kind and channel), then its two
 * data bytes (0 when the message has fewer). */
typedef struct { uint8_t status; uint8_t first; uint8_t second; } motl_midi_message;

/* audio_error ordinals */
#define MOTL_AUDIO_NO_DEVICE 0
#define MOTL_AUDIO_BAD_FORMAT 1
#define MOTL_AUDIO_BAD_BLOCK 2
#define MOTL_AUDIO_DISCONNECTED 3
#define MOTL_AUDIO_CANNOT_WRITE 4
#define MOTL_AUDIO_UNEXPECTED 5

/* midi_error ordinals */
#define MOTL_MIDI_BAD_NAME 0
#define MOTL_MIDI_UNAVAILABLE 1
#define MOTL_MIDI_UNEXPECTED 2

/* input_error ordinals */
#define MOTL_INPUT_TIMED_OUT 0
#define MOTL_INPUT_IO 1
#define MOTL_INPUT_UNEXPECTED 2

/* The default output device, in blocks of `frames` frames of `channels`
 * interleaved f32 samples at `rate`. Playback starts when the ring of
 * blocks is first full, or on close. */
uint32_t motl_audio_open(uint32_t rate, uint32_t channels, uint32_t frames, motl_audio *out);
/* A device that records to a new WAV file at path instead of playing.
 * Paced, it takes one block a period, as a device would, and counts late
 * blocks; unpaced, motl_audio_write never waits. The file is written when
 * the device is closed. */
uint32_t motl_audio_record(const uint8_t *path, uint64_t path_len, uint32_t rate, uint32_t channels, uint32_t frames,
                           bool paced, motl_audio *out);
/* One block of exactly frames * channels samples. Waits while the device
 * has no room. The first write from a thread makes it a real-time thread. */
uint32_t motl_audio_write(motl_audio *device, const float *samples, uint64_t count);
/* Blocks the device needed and didn't have, each played as silence. A
 * wait after the last write, before the close, isn't counted. */
uint64_t motl_audio_late_blocks(motl_audio *device);
/* Plays or records what was written, then closes. */
uint32_t motl_audio_close(motl_audio device);

/* Every MIDI source present now, and a new virtual destination called
 * name that other programs can send to. */
uint32_t motl_midi_open(const uint8_t *name, uint64_t name_len, motl_midi *out);
/* The oldest message not yet received, if any. Never waits. */
bool motl_midi_receive(motl_midi *input, motl_midi_message *out);
/* Messages lost because 1024 were waiting. */
uint64_t motl_midi_dropped(motl_midi *input);
void motl_midi_close(motl_midi input);

/* Up to len bytes of standard input, waiting at most timeout_ms for the
 * first (0: no limit). count 0 means the end of the input. */
uint32_t motl_read_standard_input(uint8_t *buf, uint64_t len, uint32_t timeout_ms, uint64_t *count);

#endif
