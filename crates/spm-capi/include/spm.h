#ifndef SPM_H
#define SPM_H

#include <stddef.h>
#include <stdint.h>

#define SPM_SAMPLE_RATE 22050

#define SPM_OK 0

#define SPM_STOPPED 1

#define SPM_UNSET 2

#define SPM_ERROR -1

#define SPM_INVALID_ARGUMENT -2

#define SPM_UNKNOWN_SETTING -3

#define SPM_OUT_OF_RANGE -4

#define SPM_INTERNAL_ERROR -5

#define SPM_KIND_INTEGER 0

#define SPM_KIND_BOOLEAN 1

#define SPM_KIND_VOICE 2

#define SPM_EVENT_AUDIO 1

#define SPM_EVENT_MARK 2

#define SPM_LOG_DEBUG 0

#define SPM_LOG_INFO 1

#define SPM_LOG_WARNING 2

#define SPM_LOG_ERROR 3

typedef struct spm_dictionary spm_dictionary;

typedef struct spm_engine spm_engine;

typedef struct spm_settings spm_settings;

typedef struct spm_stream spm_stream;

typedef struct spm_utterance spm_utterance;

typedef void (*spm_log_cb)(void *user, int level, const char *message);

typedef struct spm_setting_info {
  const char *name;
  const char *description;
  int kind;
  int minimum;
  int maximum;
  int has_default;
  int default_value;
} spm_setting_info;

typedef int (*spm_audio_cb)(void *user, const int16_t *samples, size_t count);

typedef void (*spm_mark_cb)(void *user, const char *name, uint64_t sample);

typedef struct spm_event {
  int kind;
  const int16_t *samples;
  size_t count;
  const char *name;
  uint64_t sample;
} spm_event;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

const char *spm_version(void);

const char *spm_last_error(void);

int spm_set_log(spm_log_cb callback, void *user, int minimum_level);

int spm_voice_count(void);

const char *spm_voice_id(int voice);

const char *spm_voice_name(int voice);

int spm_setting_count(void);

int spm_setting_at(int index, struct spm_setting_info *info);

int spm_setting_find(const char *name);

struct spm_settings *spm_settings_new(void);

struct spm_settings *spm_settings_clone(const struct spm_settings *settings);

void spm_settings_free(struct spm_settings *settings);

int spm_settings_set(struct spm_settings *settings, const char *name, int value);

int spm_settings_get(const struct spm_settings *settings, const char *name, int *value);

int spm_settings_reset(struct spm_settings *settings, const char *name);

struct spm_utterance *spm_utterance_new(void);

struct spm_utterance *spm_utterance_from_ssml(const char *ssml);

void spm_utterance_free(struct spm_utterance *utterance);

int spm_utterance_text(struct spm_utterance *utterance, const char *utf8);

int spm_utterance_mark(struct spm_utterance *utterance, const char *name);

int spm_utterance_spell(struct spm_utterance *utterance, const char *utf8);

int spm_utterance_pause(struct spm_utterance *utterance, int milliseconds);

int spm_utterance_set(struct spm_utterance *utterance, const char *name, int value);

int spm_utterance_reset(struct spm_utterance *utterance, const char *name);

int spm_utterance_adjust(struct spm_utterance *utterance, const char *name, int percent);

int spm_utterance_push(struct spm_utterance *utterance);

int spm_utterance_pop(struct spm_utterance *utterance);

struct spm_dictionary *spm_dictionary_parse(const char *utf8);

struct spm_dictionary *spm_dictionary_load(const char *path);

void spm_dictionary_free(struct spm_dictionary *dictionary);

int spm_dictionary_size(const struct spm_dictionary *dictionary);

struct spm_engine *spm_engine_new(const char *pack_path);

void spm_engine_free(struct spm_engine *engine);

void spm_engine_stop(struct spm_engine *engine);

int spm_engine_preset(struct spm_engine *engine, int voice, int *speed, int *timbre, int *melody);

const char *spm_engine_stress(struct spm_engine *engine, const char *utf8);

int spm_engine_reset_state(struct spm_engine *engine);

int spm_engine_add_dictionary(struct spm_engine *engine, const struct spm_dictionary *dictionary);

int spm_engine_clear_dictionaries(struct spm_engine *engine);

int spm_engine_speak(struct spm_engine *engine,
                     const struct spm_utterance *utterance,
                     const struct spm_settings *settings,
                     spm_audio_cb audio,
                     spm_mark_cb mark,
                     void *user);

int spm_engine_speak_text(struct spm_engine *engine,
                          const char *utf8,
                          const struct spm_settings *settings,
                          spm_audio_cb audio,
                          void *user);

struct spm_stream *spm_engine_start(struct spm_engine *engine,
                                    const struct spm_utterance *utterance,
                                    const struct spm_settings *settings);

int spm_stream_next(struct spm_stream *stream, struct spm_event *event);

int spm_stream_outcome(const struct spm_stream *stream);

void spm_stream_free(struct spm_stream *stream);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* SPM_H */
