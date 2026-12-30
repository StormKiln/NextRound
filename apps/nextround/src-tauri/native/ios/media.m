#import <AVFoundation/AVFoundation.h>
#import <UIKit/UIKit.h>

// Playback keeps cues audible with the silent switch on; mixing leaves the listener's music playing.
static BOOL nr_audio_activate(void) {
    AVAudioSession *session = [AVAudioSession sharedInstance];
    return [session setCategory:AVAudioSessionCategoryPlayback
                           mode:AVAudioSessionModeDefault
                        options:AVAudioSessionCategoryOptionMixWithOthers
                          error:nil] &&
        [session setActive:YES error:nil];
}
// Each player is owned by Rust and accessed only while its Runtime mutex is held.
void *nr_audio_create(const unsigned char *bytes, size_t length) {
    @autoreleasepool {
        nr_audio_activate();
        NSData *data = [NSData dataWithBytes:bytes length:length];
        AVAudioPlayer *player = [[AVAudioPlayer alloc] initWithData:data error:nil];
        player.volume = 1.0;
        return (__bridge_retained void *)player;
    }
}
int nr_audio_play(void *handle) {
    @autoreleasepool {
        AVAudioPlayer *player = (__bridge AVAudioPlayer *)handle;
        player.currentTime = 0;
        if ([player play]) return 1;
        // A phone call or Siri deactivates the session; take it back once it is available again.
        return nr_audio_activate() && [player play] ? 1 : 0;
    }
}
void nr_audio_stop(void *handle) {
    @autoreleasepool { [(__bridge AVAudioPlayer *)handle stop]; }
}
void nr_audio_destroy(void *handle) {
    @autoreleasepool {
        AVAudioPlayer *player = (__bridge_transfer AVAudioPlayer *)handle;
        [player stop];
    }
}
static void nr_idle_timer(BOOL disabled) {
    dispatch_async(dispatch_get_main_queue(), ^{
        UIApplication.sharedApplication.idleTimerDisabled = disabled;
    });
}
int nr_awake_create(unsigned int *identifier) {
    *identifier = 1;
    nr_idle_timer(YES);
    return 0;
}
int nr_awake_release(unsigned int identifier) {
    (void)identifier;
    nr_idle_timer(NO);
    return 0;
}
