# Métodos del anfitrión que llama el código nativo por JNI: toda app que use
# :uihost los conserva aunque active la minificación.
-keep class com.neomambi.unbound.ui.UnboundHost {
    void requestDrain();
    void measureLeaf(long, int, int, int, int);
    int leafIntrinsic(long, int, int);
}
-keep class com.neomambi.unbound.ui.NativeUi { native <methods>; }
-keep class * extends com.neomambi.unbound.ui.UnboundActivity
-keep class com.neomambi.unbound.ui.UnboundActivity
