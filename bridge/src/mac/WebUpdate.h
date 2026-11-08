// Keeps the Togeda window's Togeda up to date (Leo 2026-11-08, "what's next"
// rec 2): the app ships with the web build of its own release, and while
// online it downloads the newest one from studio.togeda.app, so web changes
// don't wait for an app release.
//
// A build lists every file with its size and SHA-256 in /app-files.json
// (web/vite.config.ts). Files the build being served already has are copied
// from it; the rest are downloaded and checked. A build is used only once all
// its files are in: <data>/Web/<build>/, named in <data>/Web/current.json.
// The newest by its build time wins against the app's own copy, so an app
// update with a newer page never runs an older download.
#pragma once

#import <Foundation/Foundation.h>

@interface TBWebUpdater : NSObject
- (instancetype)initWithBundled:(NSString*)bundled store:(NSString*)store source:(NSURL*)source;
// The folder to serve: the app's own build or a newer complete download.
- (NSString*)bestRoot;
// Checks a little after start, then every hour; a newer complete build calls onReady (main thread).
- (void)startWithServing:(NSString*)root;
- (void)checkNow;
// The build now served changed (it switched to onReady's folder).
- (void)serving:(NSString*)root;
@property(copy) void (^onReady)(NSString* root, NSString* build);
@end
