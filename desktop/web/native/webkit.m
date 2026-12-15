#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <Network/Network.h>
#import <objc/message.h>

typedef void (*TBResult)(void *, const uint8_t *, size_t, const char *);
typedef void (*TBEvent)(void *, int, const char *);
typedef void (*TBRequest)(void *, const char *, void *);
typedef int (*TBPolicy)(void *, const char *, bool, bool);
typedef void (*TBStringResult)(void *, const char *);

static NSString *TBString(const char *value) {
    return value ? [NSString stringWithUTF8String:value] : nil;
}

// WebKit implements these AppKit selectors on its own view.
@interface WKWebView (ThreadbearSelectionAndDrag)
- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)pasteboard types:(NSArray<NSPasteboardType> *)types;
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context;
@end

@interface TBWebView : WKWebView
@property BOOL sealed;
- (NSDragOperation)draggingEntered:(nullable id<NSDraggingInfo>)sender;
@end

@implementation TBWebView
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
// Let AppKit route incoming drags past the web view. A drop cannot replace the
// page or give a web panel an unsolicited local file.
- (NSDragOperation)draggingEntered:(nullable id<NSDraggingInfo>)sender { return NSDragOperationNone; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender { return NO; }
- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)pasteboard types:(NSArray<NSPasteboardType> *)types {
    if (self.sealed || ![WKWebView instancesRespondToSelector:_cmd]) return NO;
    return [super writeSelectionToPasteboard:pasteboard types:types];
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    if (self.sealed || ![WKWebView instancesRespondToSelector:_cmd]) return NSDragOperationNone;
    return [super draggingSession:session sourceOperationMaskForDraggingContext:context];
}
- (void)willOpenMenu:(NSMenu *)menu withEvent:(NSEvent *)event {
    if (self.sealed) [menu removeAllItems];
    [super willOpenMenu:menu withEvent:event];
}
- (NSMenu *)menuForEvent:(NSEvent *)event {
    return self.sealed ? nil : [super menuForEvent:event];
}
- (id)validRequestorForSendType:(NSPasteboardType)send returnType:(NSPasteboardType)receive {
    return self.sealed ? nil : [super validRequestorForSendType:send returnType:receive];
}
@end

static bool TBDisable(WKPreferences *preferences, NSString *name) {
    SEL selector = NSSelectorFromString(name);
    if (![preferences respondsToSelector:selector]) return false;
    ((void (*)(id, SEL, BOOL))objc_msgSend)(preferences, selector, NO);
    return true;
}

bool tb_wk_supports_offline(void) {
    if (@available(macOS 14.0, *)) {
        WKPreferences *preferences = [WKPreferences new];
        return TBDisable(preferences, @"_setPeerConnectionEnabled:") &&
               TBDisable(preferences, @"_setDNSPrefetchingEnabled:");
    }
    return false;
}

static bool TBSeal(WKWebViewConfiguration *config) {
    if (@available(macOS 14.0, *)) {
        if (!TBDisable(config.preferences, @"_setPeerConnectionEnabled:") ||
            !TBDisable(config.preferences, @"_setDNSPrefetchingEnabled:")) return false;
        nw_endpoint_t endpoint = nw_endpoint_create_host("127.0.0.1", "9");
        nw_proxy_config_t proxy = nw_proxy_config_create_http_connect(endpoint, NULL);
        if (!proxy) return false;
        config.websiteDataStore.proxyConfigurations = @[proxy];
        return true;
    }
    return false;
}

@interface TBWebHost : NSObject <WKNavigationDelegate, WKUIDelegate, WKURLSchemeHandler>
@property WKWebView *view;
@property NSWindow *offscreenWindow;
@property WKContentWorld *world;
@property BOOL offline;
@property BOOL isolationReady;
@property BOOL closed;
@property BOOL loadedDirectly;
@property NSString *offlineAddress;
@property NSMutableSet<id<WKURLSchemeTask>> *requests;
@property void *context;
@property TBEvent event;
@property TBRequest request;
@property TBPolicy policy;
@property BOOL offlineSubframes;
@property BOOL observesPanel;
@end

// WebKit reports a script's call to a.click() as LinkActivated and a
// click's window.open() as Other. Reuse the former Mac app's gesture check.
static BOOL TBUserInitiated(WKNavigationAction *action) {
    SEL selector = NSSelectorFromString(@"_isUserInitiated");
    return [action respondsToSelector:selector] &&
        ((BOOL (*)(id, SEL))objc_msgSend)(action, selector);
}

static WKContentRuleList *offlineRules;
static NSMutableArray *ruleWaiters;

static void TBOfflineRules(void (^done)(WKContentRuleList *)) {
    if (offlineRules) {
        done(offlineRules);
        return;
    }
    if (ruleWaiters) {
        [ruleWaiters addObject:done];
        return;
    }
    ruleWaiters = [NSMutableArray arrayWithObject:done];
    NSMutableArray *rules = [NSMutableArray arrayWithObject:
        @{@"trigger": @{@"url-filter": @".*"}, @"action": @{@"type": @"block"}}];
    for (NSString *scheme in @[@"tb-preview", @"about", @"data", @"blob"]) {
        [rules addObject:@{@"trigger": @{@"url-filter": [NSString stringWithFormat:@"^%@:", scheme]},
                           @"action": @{@"type": @"ignore-previous-rules"}}];
    }
    NSData *json = [NSJSONSerialization dataWithJSONObject:rules options:0 error:NULL];
    NSString *encoded = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
    [[WKContentRuleListStore defaultStore]
        compileContentRuleListForIdentifier:@"threadbear-offline-webkit-v2"
        encodedContentRuleList:encoded completionHandler:^(WKContentRuleList *list, NSError *error) {
        (void)error;
        dispatch_async(dispatch_get_main_queue(), ^{
            offlineRules = list;
            NSArray *callbacks = ruleWaiters;
            ruleWaiters = nil;
            for (void (^callback)(WKContentRuleList *) in callbacks) callback(list);
        });
    }];
}

@implementation TBWebHost
- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)object
                       change:(NSDictionary *)change context:(void *)context {
    if (object == self.view) [self publish:4 text:nil];
}
- (void)publish:(int)event text:(NSString *)text {
    if (!self.closed && self.event) self.event(self.context, event, text.UTF8String);
}
- (void)webView:(WKWebView *)view didStartProvisionalNavigation:(WKNavigation *)navigation {
    [self publish:1 text:view.URL.absoluteString];
}
- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
    [self publish:2 text:view.URL.absoluteString];
}
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self publish:3 text:error.localizedDescription];
}
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self publish:3 text:error.localizedDescription];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    [self publish:3 text:@"WebKit stopped the page"];
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
    NSURL *url = action.request.URL;
    NSString *address = url.absoluteString;
    if (action.shouldPerformDownload) {
        reply(WKNavigationActionPolicyCancel);
        return;
    }
    if (self.offline) {
        if (!action.targetFrame) { reply(WKNavigationActionPolicyCancel); return; }
        BOOL allowed = NO;
        if (action.targetFrame.mainFrame) {
            NSString *withoutFragment = [[address componentsSeparatedByString:@"#"] firstObject];
            allowed = [withoutFragment isEqualToString:self.offlineAddress] ||
                (self.loadedDirectly && [address isEqualToString:@"about:blank"]);
            self.loadedDirectly = NO;
        } else {
            allowed = [address isEqualToString:@"about:blank"] || [address isEqualToString:@"about:srcdoc"];
            if (!allowed && self.offlineSubframes && [url.scheme isEqualToString:@"tb-preview"]) {
                NSURL *home = [NSURL URLWithString:self.offlineAddress];
                allowed = [url.host isEqualToString:home.host] && !url.port && !url.user;
            }
        }
        reply(allowed ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
        return;
    }
    BOOL web = [url.scheme isEqualToString:@"https"] || [url.scheme isEqualToString:@"http"];
    if (!web && !(self.policy && [url.scheme isEqualToString:@"data"])) {
        reply(WKNavigationActionPolicyCancel);
        return;
    }
    if (!action.targetFrame) {
        // WebKit asks its UI delegate about popups. Let it reach that callback,
        // which routes the request without creating a window.
        reply(web ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
        return;
    }
    if (self.policy && action.targetFrame.mainFrame) {
        BOOL linkOrForm = action.navigationType == WKNavigationTypeLinkActivated ||
                          action.navigationType == WKNavigationTypeFormSubmitted;
        int decision = self.policy(self.context, address.UTF8String,
                                   linkOrForm && TBUserInitiated(action), false);
        reply(decision == 1 ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
        return;
    }
    reply(web ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (WKWebView *)webView:(WKWebView *)view createWebViewWithConfiguration:(WKWebViewConfiguration *)config
    forNavigationAction:(WKNavigationAction *)action windowFeatures:(WKWindowFeatures *)features {
    NSURL *url = action.request.URL;
    BOOL web = [url.scheme isEqualToString:@"https"] || [url.scheme isEqualToString:@"http"];
    if (!self.offline && self.policy && web && TBUserInitiated(action)) {
        if (self.policy(self.context, url.absoluteString.UTF8String, true, true) == 1) {
            [view loadRequest:action.request];
        }
    }
    return nil;
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))reply {
    reply(response.canShowMIMEType ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyCancel);
}
- (void)webView:(WKWebView *)view startURLSchemeTask:(id<WKURLSchemeTask>)task {
    [self.requests addObject:task];
    if (self.request && !self.closed && [task.request.HTTPMethod isEqualToString:@"GET"]) {
        self.request(self.context, task.request.URL.absoluteString.UTF8String, (__bridge void *)task);
    } else {
        [self.requests removeObject:task];
        [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorResourceUnavailable userInfo:nil]];
    }
}
- (void)webView:(WKWebView *)view stopURLSchemeTask:(id<WKURLSchemeTask>)task {
    [self.requests removeObject:task];
}
- (void)webView:(WKWebView *)view requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)origin
    initiatedByFrame:(WKFrameInfo *)frame type:(WKMediaCaptureType)type
    decisionHandler:(void (^)(WKPermissionDecision))reply {
    reply(WKPermissionDecisionDeny);
}
- (void)webView:(WKWebView *)view runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))reply {
    reply(nil);
}
@end

void tb_wk_answer(void *handle, void *taskHandle, const char *mime, const char *policy,
                  const uint8_t *bytes, size_t size) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    id<WKURLSchemeTask> task = (__bridge id<WKURLSchemeTask>)taskHandle;
    if (host.closed || ![host.requests containsObject:task]) return;
    [host.requests removeObject:task];
    NSMutableDictionary *headers = [@{@"Content-Type": TBString(mime) ?: @"text/plain",
                                        @"X-Content-Type-Options": @"nosniff"} mutableCopy];
    if (policy) headers[@"Content-Security-Policy"] = TBString(policy);
    NSHTTPURLResponse *response = [[NSHTTPURLResponse alloc] initWithURL:task.request.URL
        statusCode:mime ? 200 : 404 HTTPVersion:@"HTTP/1.1" headerFields:headers];
    [task didReceiveResponse:response];
    if (mime && size > 0) [task didReceiveData:[NSData dataWithBytes:bytes length:size]];
    [task didFinish];
}

void *tb_wk_open(void *parent, bool offline, bool scripts, bool privateData,
                 void *context, TBEvent event, TBRequest request) {
    TBWebHost *host = [TBWebHost new];
    host.offline = offline;
    host.context = context;
    host.event = event;
    host.request = request;
    host.requests = [NSMutableSet set];
    host.world = [WKContentWorld worldWithName:@"Threadbear offline renderer"];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    if (offline || privateData) config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    config.defaultWebpagePreferences.allowsContentJavaScript = scripts;
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    if (offline) {
        host.isolationReady = TBSeal(config);
        config.limitsNavigationsToAppBoundDomains = YES;
        [config setURLSchemeHandler:host forURLScheme:@"tb-preview"];
    }
    TBWebView *view = [[TBWebView alloc] initWithFrame:NSMakeRect(0, 0, 1200, 900) configuration:config];
    view.sealed = offline;
    host.view = view;
    host.view.navigationDelegate = host;
    host.view.UIDelegate = host;
    [host.view unregisterDraggedTypes];
    if (@available(macOS 12.0, *)) {
        if (offline) host.view.underPageBackgroundColor = NSColor.clearColor;
    }
    if (parent) {
        host.view.hidden = YES;
        [(__bridge NSView *)parent addSubview:host.view];
    } else {
        host.offscreenWindow = [[NSWindow alloc] initWithContentRect:host.view.frame
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        host.offscreenWindow.releasedWhenClosed = NO;
        host.offscreenWindow.contentView = host.view;
    }
    return (__bridge_retained void *)host;
}

void tb_wk_load(void *handle, const char *address, const char *markup) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    NSString *url = TBString(address);
    NSString *html = TBString(markup);
    void (^load)(void) = ^{
        if (host.closed) return;
        if (html) {
            host.loadedDirectly = YES;
            [host.view loadHTMLString:html baseURL:nil];
        } else if (url) {
            if (host.offline) host.offlineAddress = url;
            NSURL *target = [NSURL URLWithString:url];
            if (target) [host.view loadRequest:[NSURLRequest requestWithURL:target]];
            else [host publish:3 text:@"Invalid page address"];
        }
    };
    if (!host.offline) { load(); return; }
    if (!host.isolationReady) {
        [host publish:3 text:@"This version of macOS cannot keep the preview offline"];
        return;
    }
    TBOfflineRules(^(WKContentRuleList *list) {
        if (host.closed) return;
        if (!list) {
            [host publish:3 text:@"WebKit could not install the offline content rules"];
            return;
        }
        [host.view.configuration.userContentController addContentRuleList:list];
        load();
    });
}

void tb_wk_close(void *handle) {
    TBWebHost *host = (__bridge_transfer TBWebHost *)handle;
    host.closed = YES;
    if (host.observesPanel) {
        for (NSString *key in @[@"title", @"URL", @"canGoBack", @"loading"]) {
            [host.view removeObserver:host forKeyPath:key];
        }
    }
    host.view.navigationDelegate = nil;
    host.view.UIDelegate = nil;
    [host.view stopLoading];
    [host.view removeFromSuperview];
    [host.offscreenWindow close];
    host.offscreenWindow = nil;
    host.view = nil;
    [host.requests removeAllObjects];
}

void *tb_wk_view(void *handle) { return (__bridge void *)((__bridge TBWebHost *)handle).view; }

void tb_wk_size(void *handle, double width, double height, bool dark) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    [host.offscreenWindow setContentSize:NSMakeSize(width, height)];
    [host.view setFrameSize:NSMakeSize(width, height)];
    host.view.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
}

@interface WKWebView (ThreadbearScriptEvaluation)
- (void)_callAsyncJavaScript:(NSString *)body arguments:(NSDictionary *)arguments
    inFrame:(WKFrameInfo *)frame inContentWorld:(WKContentWorld *)world
    withUserGesture:(BOOL)gesture completionHandler:(void (^)(id, NSError *))completion;
- (void)_evaluateJavaScriptWithoutUserGesture:(NSString *)script
    completionHandler:(void (^)(id, NSError *))completion;
@end

void tb_wk_eval(void *handle, bool isolated, bool gesture, const char *body, const char *args,
                const char *expression, void *context, TBResult result) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    NSDictionary *arguments = args ? [NSJSONSerialization JSONObjectWithData:
        [TBString(args) dataUsingEncoding:NSUTF8StringEncoding] options:0 error:NULL] : @{};
    WKContentWorld *world = isolated ? host.world : WKContentWorld.pageWorld;
    void (^completion)(id, NSError *) = ^(id value, NSError *error) {
        NSData *data = error ? nil : [NSJSONSerialization dataWithJSONObject:value ?: NSNull.null
            options:NSJSONWritingFragmentsAllowed error:&error];
        result(context, data.bytes, data.length, error.localizedDescription.UTF8String);
    };
    if ([host.view respondsToSelector:@selector(_callAsyncJavaScript:arguments:inFrame:inContentWorld:withUserGesture:completionHandler:)]) {
        [host.view _callAsyncJavaScript:TBString(body) arguments:arguments inFrame:nil
            inContentWorld:world withUserGesture:gesture completionHandler:completion];
    } else if (isolated || gesture) {
        [host.view callAsyncJavaScript:TBString(body) arguments:arguments inFrame:nil
            inContentWorld:world completionHandler:completion];
    } else if (expression && [host.view respondsToSelector:@selector(_evaluateJavaScriptWithoutUserGesture:completionHandler:)]) {
        [host.view _evaluateJavaScriptWithoutUserGesture:TBString(expression) completionHandler:completion];
    } else {
        result(context, NULL, 0, "This WebKit cannot evaluate the panel script without a user gesture");
    }
}

void tb_wk_snapshot(void *handle, double width, double height, double pixels, void *context, TBResult result) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    WKSnapshotConfiguration *config = [WKSnapshotConfiguration new];
    config.rect = NSMakeRect(0, 0, width, height);
    config.snapshotWidth = @(pixels);
    [host.view takeSnapshotWithConfiguration:config completionHandler:^(NSImage *image, NSError *error) {
        NSBitmapImageRep *bitmap = image.TIFFRepresentation ? [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation] : nil;
        NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        result(context, png.bytes, png.length, png ? NULL : (error.localizedDescription.UTF8String ?: "WebKit returned no picture"));
    }];
}

void tb_wk_panel_policy(void *handle, TBPolicy policy, bool subframes) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    host.policy = policy;
    host.offlineSubframes = subframes;
    if (!host.observesPanel) {
        for (NSString *key in @[@"title", @"URL", @"canGoBack", @"loading"]) {
            [host.view addObserver:host forKeyPath:key options:0 context:NULL];
        }
        host.observesPanel = YES;
    }
}

void tb_wk_user_script(void *handle, const char *source, bool isolated, bool mainOnly) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    WKUserScript *script = [[WKUserScript alloc] initWithSource:TBString(source)
        injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:mainOnly
        inContentWorld:isolated ? host.world : WKContentWorld.pageWorld];
    [host.view.configuration.userContentController addUserScript:script];
}

void *tb_wk_keep_request(void *handle, void *taskHandle) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    id<WKURLSchemeTask> task = (__bridge id<WKURLSchemeTask>)taskHandle;
    return (__bridge_retained void *)@[host, task];
}

void tb_wk_finish_request(void *token, const char *mime, const char *policy, const uint8_t *bytes, size_t size) {
    NSArray *request = (__bridge_transfer NSArray *)token;
    NSString *type = TBString(mime);
    NSString *csp = TBString(policy);
    NSData *data = bytes ? [NSData dataWithBytes:bytes length:size] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        tb_wk_answer((__bridge void *)request[0], (__bridge void *)request[1],
                     type.UTF8String, csp.UTF8String, data.bytes, data.length);
    });
}

void tb_wk_property(void *handle, int property, void *context, TBStringResult result) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    NSString *value = property == 0 ? host.view.title : host.view.URL.absoluteString;
    result(context, value.UTF8String);
}

bool tb_wk_can_go_back(void *handle) { return ((__bridge TBWebHost *)handle).view.canGoBack; }
bool tb_wk_loading(void *handle) { return ((__bridge TBWebHost *)handle).view.loading; }
void tb_wk_go_back(void *handle) { [((__bridge TBWebHost *)handle).view goBack]; }
void tb_wk_zoom(void *handle, double factor) {
    if (@available(macOS 11.0, *)) ((__bridge TBWebHost *)handle).view.pageZoom = factor;
}
void tb_wk_focus(void *handle) {
    WKWebView *view = ((__bridge TBWebHost *)handle).view;
    [view.window makeFirstResponder:view];
}
void tb_wk_edit(void *handle, const char *name) {
    WKWebView *view = ((__bridge TBWebHost *)handle).view;
    SEL action = NSSelectorFromString([TBString(name) stringByAppendingString:@":"]);
    NSResponder *target = view.window.firstResponder;
    if ([target respondsToSelector:action]) {
        [NSApp sendAction:action to:target from:view];
    }
}
void tb_wk_media(void *handle, bool hidden) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    if (@available(macOS 12.0, *)) {
        if (hidden) [host.view pauseAllMediaPlaybackWithCompletionHandler:nil];
        [host.view setAllMediaPlaybackSuspended:hidden completionHandler:nil];
    }
}

// Exercise the native drop decision without moving the user's pointer.
bool tb_wk_accepts_scripted_drop(void *handle) {
    TBWebHost *host = (__bridge TBWebHost *)handle;
    return [(TBWebView *)host.view draggingEntered:nil] != NSDragOperationNone;
}
