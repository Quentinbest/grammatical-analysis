#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Vision/Vision.h>
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <stdbool.h>
#import <stdint.h>
#import <stdlib.h>
#import <string.h>

static char *ga_strdup_nsstring(NSString *str) {
    if (!str) {
        return NULL;
    }
    const char *utf8 = [str UTF8String];
    if (!utf8) {
        return NULL;
    }
    size_t len = strlen(utf8);
    char *copy = (char *)malloc(len + 1);
    if (!copy) {
        return NULL;
    }
    memcpy(copy, utf8, len + 1);
    return copy;
}

void ga_native_free_string(char *ptr) {
    if (ptr) {
        free(ptr);
    }
}

bool ga_ocr_preflight_screen_capture(void) {
    return CGPreflightScreenCaptureAccess();
}

bool ga_ocr_request_screen_capture(void) {
    return CGRequestScreenCaptureAccess();
}

void ga_ocr_warmup(void) {
    @autoreleasepool {
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        if (!cs) {
            return;
        }
        CGContextRef ctx = CGBitmapContextCreate(NULL, 32, 32, 8, 32 * 4, cs, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(cs);
        if (!ctx) {
            return;
        }
        CGImageRef img = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        if (!img) {
            return;
        }
        VNRecognizeTextRequest *req = [[VNRecognizeTextRequest alloc] init];
        req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        req.recognitionLanguages = @[@"en-US"];
        req.usesLanguageCorrection = YES;
        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:img options:@{}];
        NSError *err = nil;
        [handler performRequests:@[req] error:&err];
        CGImageRelease(img);
    }
}

char *ga_ocr_recognize_image_file(const char *path_utf8, char **out_error) {
    @autoreleasepool {
        if (!path_utf8 || path_utf8[0] == '\0') {
            if (out_error) {
                *out_error = ga_strdup_nsstring(@"empty image path");
            }
            return NULL;
        }

        NSString *path = [NSString stringWithUTF8String:path_utf8];
        NSURL *url = [NSURL fileURLWithPath:path];
        if (!url) {
            if (out_error) {
                *out_error = ga_strdup_nsstring(@"invalid file URL");
            }
            return NULL;
        }

        __block NSMutableArray *items = [NSMutableArray array];
        __block NSError *visionError = nil;

        VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc]
            initWithCompletionHandler:^(VNRequest *req, NSError *err) {
                if (err) {
                    visionError = err;
                    return;
                }
                for (VNRecognizedTextObservation *obs in req.results) {
                    NSArray<VNRecognizedText *> *candidates = [obs topCandidates:1];
                    VNRecognizedText *best = candidates.firstObject;
                    if (!best || best.string.length == 0) {
                        continue;
                    }
                    CGRect box = obs.boundingBox;
                    [items addObject:@{
                        @"text": best.string,
                        @"x": @(box.origin.x),
                        @"y": @(box.origin.y),
                        @"w": @(box.size.width),
                        @"h": @(box.size.height),
                    }];
                }
            }];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.recognitionLanguages = @[@"en-US", @"en-GB"];
        request.usesLanguageCorrection = YES;

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithURL:url options:@{}];
        NSError *performError = nil;
        BOOL ok = [handler performRequests:@[request] error:&performError];
        if (!ok || performError || visionError) {
            NSError *err = performError ? performError : visionError;
            if (out_error) {
                *out_error = ga_strdup_nsstring(err.localizedDescription ?: @"Vision OCR failed");
            }
            return NULL;
        }

        NSError *jsonError = nil;
        NSData *jsonData = [NSJSONSerialization dataWithJSONObject:items options:0 error:&jsonError];
        if (!jsonData || jsonError) {
            if (out_error) {
                *out_error = ga_strdup_nsstring(jsonError.localizedDescription ?: @"JSON encode failed");
            }
            return NULL;
        }
        NSString *jsonStr = [[NSString alloc] initWithData:jsonData encoding:NSUTF8StringEncoding];
        return ga_strdup_nsstring(jsonStr);
    }
}

// Render a PNG test fixture (single or two-column, light or dark mode) for offline OCR benchmarking.
bool ga_ocr_render_benchmark_png(
    const char *path_utf8,
    const char *left_text_utf8,
    const char *right_text_utf8,
    int width,
    int height,
    bool dark_mode
) {
    @autoreleasepool {
        if (!path_utf8 || !left_text_utf8 || width <= 0 || height <= 0) {
            return false;
        }
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL
                          pixelsWide:width
                          pixelsHigh:height
                       bitsPerSample:8
                     samplesPerPixel:4
                            hasAlpha:YES
                            isPlanar:NO
                      colorSpaceName:NSCalibratedRGBColorSpace
                         bytesPerRow:0
                        bitsPerPixel:0];
        if (!rep) {
            return false;
        }
        NSGraphicsContext *ctx = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
        [NSGraphicsContext saveGraphicsState];
        [NSGraphicsContext setCurrentContext:ctx];

        NSColor *bg = dark_mode
            ? [NSColor colorWithCalibratedRed:0.10 green:0.12 blue:0.16 alpha:1.0]
            : [NSColor colorWithCalibratedRed:0.98 green:0.98 blue:0.97 alpha:1.0];
        NSColor *fg = dark_mode
            ? [NSColor colorWithCalibratedRed:0.95 green:0.96 blue:0.98 alpha:1.0]
            : [NSColor colorWithCalibratedRed:0.08 green:0.08 blue:0.10 alpha:1.0];

        [bg setFill];
        NSRectFill(NSMakeRect(0, 0, width, height));

        NSMutableParagraphStyle *para = [[NSMutableParagraphStyle alloc] init];
        para.lineBreakMode = NSLineBreakByWordWrapping;
        para.lineSpacing = 8.0;

        NSDictionary *attrs = @{
            NSFontAttributeName: [NSFont systemFontOfSize:26.0 weight:NSFontWeightRegular],
            NSForegroundColorAttributeName: fg,
            NSParagraphStyleAttributeName: para,
        };

        NSString *leftStr = [NSString stringWithUTF8String:left_text_utf8];
        if (right_text_utf8 && right_text_utf8[0] != '\0') {
            NSString *rightStr = [NSString stringWithUTF8String:right_text_utf8];
            CGFloat pad = 40.0;
            CGFloat gutter = 56.0;
            CGFloat colW = ((CGFloat)width - pad * 2.0 - gutter) / 2.0;
            [leftStr drawInRect:NSMakeRect(pad, pad, colW, (CGFloat)height - pad * 2.0)
                 withAttributes:attrs];
            [rightStr drawInRect:NSMakeRect(pad + colW + gutter, pad, colW, (CGFloat)height - pad * 2.0)
                  withAttributes:attrs];
        } else {
            CGFloat pad = 48.0;
            [leftStr drawInRect:NSMakeRect(pad, pad, (CGFloat)width - pad * 2.0, (CGFloat)height - pad * 2.0)
                 withAttributes:attrs];
        }

        [NSGraphicsContext restoreGraphicsState];
        NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        if (!png) {
            return false;
        }
        NSString *outPath = [NSString stringWithUTF8String:path_utf8];
        return [png writeToFile:outPath atomically:YES];
    }
}

// Offline AVSpeechSynthesizer singleton retained across calls.
static AVSpeechSynthesizer *ga_shared_synthesizer(void) {
    static AVSpeechSynthesizer *synth = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        synth = [[AVSpeechSynthesizer alloc] init];
    });
    return synth;
}

static AVSpeechSynthesisVoice *ga_select_voice(NSString *locale) {
    NSString *target = (locale && locale.length > 0) ? locale : @"en-US";
    AVSpeechSynthesisVoice *best = nil;
    for (AVSpeechSynthesisVoice *voice in [AVSpeechSynthesisVoice speechVoices]) {
        if ([voice.language caseInsensitiveCompare:target] == NSOrderedSame) {
            if (!best || voice.quality > best.quality) {
                best = voice;
            }
        }
    }
    if (best) {
        return best;
    }
    return [AVSpeechSynthesisVoice voiceWithLanguage:target];
}

int ga_tts_speak(const char *text_utf8, const char *locale_utf8, float rate) {
    @autoreleasepool {
        if (!text_utf8 || text_utf8[0] == '\0') {
            return 1;
        }
        NSString *text = [NSString stringWithUTF8String:text_utf8];
        NSString *locale = locale_utf8 ? [NSString stringWithUTF8String:locale_utf8] : @"en-US";
        AVSpeechSynthesizer *synth = ga_shared_synthesizer();
        if (synth.isSpeaking || synth.isPaused) {
            [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        }
        AVSpeechUtterance *utterance = [AVSpeechUtterance speechUtteranceWithString:text];
        utterance.voice = ga_select_voice(locale);
        if (rate > 0.0f && rate <= 1.0f) {
            utterance.rate = rate;
        } else {
            utterance.rate = AVSpeechUtteranceDefaultSpeechRate;
        }
        [synth speakUtterance:utterance];
        return 0;
    }
}

int ga_tts_stop(void) {
    @autoreleasepool {
        AVSpeechSynthesizer *synth = ga_shared_synthesizer();
        if (synth.isSpeaking || synth.isPaused) {
            [synth stopSpeakingAtBoundary:AVSpeechBoundaryImmediate];
        }
        return 0;
    }
}

typedef struct {
    double x;
    double y;
    double width;
    double height;
    double scale_factor;
} GaScreenVisibleFrame;

// Keep Tauri's managed NSWindow class intact (no object_setClass swizzling, which
// crashes AppKit KVO on -[NSWindow dealloc]).
void ga_configure_floating_window(void *ns_window_ptr, int64_t window_level) {
    @autoreleasepool {
        if (!ns_window_ptr) {
            return;
        }
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        NSWindowCollectionBehavior behavior =
            NSWindowCollectionBehaviorCanJoinAllSpaces |
            NSWindowCollectionBehaviorIgnoresCycle |
            NSWindowCollectionBehaviorFullScreenAuxiliary;
        [window setCollectionBehavior:behavior];
        [window setHidesOnDeactivate:NO];
        [window setLevel:(NSWindowLevel)window_level];
    }
}

void ga_order_front_regardless(void *ns_window_ptr) {
    @autoreleasepool {
        if (!ns_window_ptr) {
            return;
        }
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        [window orderFrontRegardless];
    }
}

void ga_invalidate_shadow(void *ns_window_ptr) {
    @autoreleasepool {
        if (!ns_window_ptr) {
            return;
        }
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        [window invalidateShadow];
    }
}

void ga_make_key_and_order_front(void *ns_window_ptr) {
    @autoreleasepool {
        if (!ns_window_ptr) {
            return;
        }
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        [window makeKeyAndOrderFront:nil];
    }
}

bool ga_current_cursor_logical(double *out_x, double *out_y) {
    @autoreleasepool {
        if (!out_x || !out_y) {
            return false;
        }
        NSArray<NSScreen *> *screens = [NSScreen screens];
        if (!screens || screens.count == 0) {
            return false;
        }
        double primaryHeight = (double)screens.firstObject.frame.size.height;
        NSPoint loc = [NSEvent mouseLocation];
        *out_x = (double)loc.x;
        *out_y = primaryHeight - (double)loc.y;
        return true;
    }
}

bool ga_visible_frame_for_point(double logical_x, double logical_y, GaScreenVisibleFrame *out_frame) {
    @autoreleasepool {
        if (!out_frame) {
            return false;
        }
        NSArray<NSScreen *> *screens = [NSScreen screens];
        if (!screens || screens.count == 0) {
            return false;
        }
        double primaryHeight = (double)screens.firstObject.frame.size.height;
        NSScreen *matched = nil;
        for (NSScreen *screen in screens) {
            NSRect frame = screen.frame;
            double cgTop = primaryHeight - ((double)frame.origin.y + (double)frame.size.height);
            double x0 = (double)frame.origin.x;
            double y0 = cgTop;
            double w = (double)frame.size.width;
            double h = (double)frame.size.height;
            if (logical_x >= x0 && logical_x < x0 + w &&
                logical_y >= y0 && logical_y < y0 + h) {
                matched = screen;
                break;
            }
        }
        if (!matched) {
            return false;
        }
        NSRect vf = matched.visibleFrame;
        double scale = matched.backingScaleFactor > 0.0 ? (double)matched.backingScaleFactor : 1.0;
        double vfCgTop = primaryHeight - ((double)vf.origin.y + (double)vf.size.height);
        out_frame->x = (double)vf.origin.x;
        out_frame->y = vfCgTop;
        out_frame->width = (double)vf.size.width;
        out_frame->height = (double)vf.size.height;
        out_frame->scale_factor = scale;
        return true;
    }
}
