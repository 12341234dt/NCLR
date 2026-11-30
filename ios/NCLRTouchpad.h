#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

@interface NCLRTouchpadProfile : NSObject

@property (nonatomic, copy) NSString *movement;
@property (nonatomic, copy) NSString *interaction;
/// The whole touchpad's opacity, multiplied by each control's opacity.
@property (nonatomic, assign) CGFloat opacity;

- (instancetype)initWithDocumentsDirectory:(NSString *)documentsDirectory NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;
- (BOOL)prepareForGameWithError:(NSError * _Nullable * _Nullable)error;
- (BOOL)saveWithError:(NSError * _Nullable * _Nullable)error;

@end

NSArray<NSString *> *NCLRTouchpadSceneTitles(void);
UIView *NCLRTouchpadPreview(NCLRTouchpadProfile *profile, NSUInteger sceneIndex);

@interface NCLRTouchpadEditorController : UIViewController

- (instancetype)initWithProfile:(NCLRTouchpadProfile *)profile;
- (instancetype)initWithNibName:(nullable NSString *)nibNameOrNil bundle:(nullable NSBundle *)nibBundleOrNil NS_UNAVAILABLE;
- (instancetype)initWithCoder:(NSCoder *)coder NS_UNAVAILABLE;

@end

NS_ASSUME_NONNULL_END
